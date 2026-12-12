import Foundation

/// Output of `bzclient status --all --json` (docs/approach/macos-app.md).
/// Lenient on purpose: unknown fields are ignored and optional fields may be missing.
public struct StatusReport: Codable, Equatable {
    public var v: Int?
    /// The version of the `bzclient` that wrote this report (the bundled one). Nil from older engines.
    public var engineVersion: String?
    public var daemon: DaemonInfo?
    public var backups: [BackupStatus]

    public init(v: Int? = 1, engineVersion: String? = nil, daemon: DaemonInfo? = nil, backups: [BackupStatus] = []) {
        self.v = v
        self.engineVersion = engineVersion
        self.daemon = daemon
        self.backups = backups
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        v = try c.decodeIfPresent(Int.self, forKey: .v)
        engineVersion = try c.decodeIfPresent(String.self, forKey: .engineVersion)
        daemon = try c.decodeIfPresent(DaemonInfo.self, forKey: .daemon)
        backups = try c.decodeIfPresent([BackupStatus].self, forKey: .backups) ?? []
    }

    /// The highest `v` this build understands. A larger one still decodes (unknown fields are
    /// ignored), but the app tells the user to update.
    public static let supportedVersion = 1
    public var isNewerThanSupported: Bool { (v ?? 1) > Self.supportedVersion }

    /// A running daemon whose engine differs from the bundled one: it started before an update
    /// replaced the binary (docs/approach/app-updates.md#daemon-handover). Unknown versions (older
    /// engines) never count as a mismatch.
    public var daemonRunsOtherVersion: Bool {
        guard let daemon, !daemon.isStopped, let running = daemon.version, let bundled = engineVersion else { return false }
        return running != bundled
    }

    public static func decode(_ data: Data) throws -> StatusReport {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        return try d.decode(StatusReport.self, from: data)
    }
}

public struct DaemonInfo: Codable, Equatable {
    public var running: Bool?
    public var pid: Int?
    /// `stopped` | `idle` | `scanning` | `uploading` | `paused` (other values are kept as-is).
    public var state: String?
    public var paused: Bool?
    public var startedAt: Double?
    public var lastError: String?
    /// The engine version the daemon runs (`daemon.json`). Nil from older daemons.
    public var version: String?

    public init(running: Bool? = true, pid: Int? = nil, state: String? = "idle",
                paused: Bool? = false, startedAt: Double? = nil, lastError: String? = nil, version: String? = nil) {
        self.running = running; self.pid = pid; self.state = state
        self.paused = paused; self.startedAt = startedAt; self.lastError = lastError; self.version = version
    }

    public var isPaused: Bool { paused == true || state == "paused" }
    public var isStopped: Bool { running == false || state == "stopped" }
    public var isWorking: Bool { state == "scanning" || state == "uploading" }
}

public struct HealthProblem: Codable, Equatable {
    public var condition: String
    public var detail: String?
    /// The engine's own verdict: `problem` | `progress` | `info`. Nil from older engines, where
    /// `kind` falls back to the app's table of conditions.
    public var reportedKind: String?

    public init(condition: String, detail: String? = nil, reportedKind: String? = nil) {
        self.condition = condition; self.detail = detail; self.reportedKind = reportedKind
    }

    private enum CodingKeys: String, CodingKey {
        case condition, detail
        case reportedKind = "kind"
    }

    public enum Kind: Equatable {
        /// Files are waiting: progress, not a problem.
        case progress
        /// True but not actionable (`unverified`).
        case informational
        /// The backup isn't registered yet.
        case notSetUp
        /// Needs the user's attention.
        case problem
    }

    /// What to do with this entry. `unregistered` always means "not set up". Otherwise the engine's
    /// `kind` wins when it sends one; for an older engine, a table of the conditions in bzengine's
    /// HEALTH_CONDITIONS. Anything unknown is a problem: a new condition is never hidden.
    public var kind: Kind {
        if condition == "unregistered" { return .notSetUp }
        switch reportedKind {
        case "problem"?: return .problem
        case "progress"?: return .progress
        case "info"?: return .informational
        default: break // missing, or a kind from the future: classify by name
        }
        switch condition {
        case "pending": return .progress
        case "unverified", "drive_absent": return .informational
        // stale, rejected, unreadable, moved, full_disk_access, drives, recovery, catalog, and anything unknown.
        default: return .problem
        }
    }

    public var isProblem: Bool { kind == .problem }

    /// The backup was registered by another Mac (`bzclient takeover` moves it here).
    public var isMoved: Bool { condition == "moved" }

    /// `stale` because nothing has ever completed: expected during the first backup.
    public var isNoCompletedBackup: Bool {
        condition == "stale" && (detail ?? "").lowercased().contains("no completed backup recorded")
    }

    /// Files macOS refuses to let Glaze read: the engine's `full_disk_access` condition. An engine
    /// that sends `kind` also sends that condition, so the EPERM guess below applies only to an older
    /// engine's `unreadable` (no `kind`). Other unreadable errors are just unreadable files.
    public var isFullDiskAccess: Bool {
        if condition == "full_disk_access" { return true }
        guard condition == "unreadable", reportedKind == nil else { return false }
        let d = (detail ?? "").lowercased()
        return d.contains("operation not permitted") || d.contains("eperm")
    }

    /// The words to show. `backblaze`: an upload there is never called a backup.
    public func text(backblaze: Bool) -> String {
        if condition == "stale" {
            let noun = backblaze ? "upload" : "backup"
            if isNoCompletedBackup { return "No completed \(noun) yet" }
            guard let hours = Self.ageInHours(detail) else { return "No recent \(noun)" }
            let age = hours < 48 ? Strings.plural(hours, "hour", "hours") : Strings.plural(hours / 24, "day", "days")
            return "No \(noun) for \(age)"
        }
        if condition == "rejected" {
            if let n = Self.leadingCount(detail) { return "\(Strings.plural(n, "file", "files")) couldn’t be uploaded" }
            return "Some files couldn’t be uploaded"
        }
        return text
    }

    /// The engine's age ("2d0h" or "27h05") in "last complete backup 2d0h ago >24h" and
    /// "no completed backup in 2d0h since registration", as whole hours.
    static func ageInHours(_ detail: String?) -> Int? {
        for word in (detail ?? "").split(separator: " ") {
            let parts = word.split(separator: "d", omittingEmptySubsequences: false)
            if parts.count == 2, let days = Int(parts[0]), parts[1].hasSuffix("h"), let h = Int(parts[1].dropLast()) {
                return days * 24 + h
            }
            let hm = word.split(separator: "h", omittingEmptySubsequences: false)
            if hm.count == 2, let h = Int(hm[0]), hm[1].count == 2, Int(hm[1]) != nil { return h }
        }
        return nil
    }

    public var text: String {
        if condition == "stale" || condition == "rejected" { return text(backblaze: false) }
        if condition == "recovery" { return "Recovery key not set up" }
        if condition == "catalog", (detail ?? "").isEmpty { return "Recovery catalog not published" }
        if isMoved { return "This backup belongs to another Mac" }
        if condition == "full_disk_access" { return "Glaze needs Full Disk Access" }
        if condition == "unreadable", !isFullDiskAccess {
            if let n = Self.leadingCount(detail) { return "\(Strings.plural(n, "file", "files")) couldn't be read" }
            return "Some files couldn't be read"
        }
        if let d = detail, !d.isEmpty { return d }
        return condition.replacingOccurrences(of: "_", with: " ")
    }

    /// "1,204 files can't be read" -> 1204.
    static func leadingCount(_ detail: String?) -> Int? {
        guard let d = detail?.trimmingCharacters(in: .whitespaces) else { return nil }
        let digits = d.prefix { $0.isNumber || $0 == "," || $0 == "." }
        return Int(digits.filter(\.isNumber))
    }
}

/// A recorded folder that isn't there now, usually a drive that's unplugged.
public struct AbsentSource: Codable, Equatable {
    public var path: String
    /// A friendly volume name ("Photos SSD"); can be the path when the engine has nothing better.
    public var label: String?
    public var since: Double?

    public init(path: String, label: String? = nil, since: Double? = nil) {
        self.path = path; self.label = label; self.since = since
    }

    /// What to call it: the label, else the last part of the path.
    public var displayName: String {
        if let l = label, !l.isEmpty, !l.hasPrefix("/") { return l }
        let last = (path as NSString).lastPathComponent
        return last.isEmpty ? path : last
    }
}

public struct BackupStatus: Codable, Equatable, Identifiable {
    public var name: String
    public var registered: Bool?
    public var server: String?
    /// `glaze` | `backblaze`.
    public var destination: String?
    /// `ready` | `not_set_up` | `unsupported` | `unregistered`.
    public var recovery: String?
    public var sources: [String]
    public var files: Int
    public var uploaded: Int
    public var pending: Int
    public var rejected: Int
    public var lastBackupAt: Double?
    /// Epoch seconds of the last pass that finished with nothing left to do; nil until the first one,
    /// and absent from older engines.
    public var lastCompletePassAt: Double?
    /// Recorded folders that aren't there right now (an unplugged drive).
    public var absentSources: [AbsentSource]
    public var health: [HealthProblem]
    /// What the user calls this backup; nil when they never named it.
    public var label: String?
    /// The email address signed in with; nil from older engines.
    public var account: String?

    public var id: String { name }
    /// The name to show. `name` is the id `bzclient --profile` takes.
    public var displayName: String {
        if let l = label, !l.isEmpty { return l }
        return name
    }
    /// Where it goes: the server's host, or "Backblaze".
    public var destinationName: String {
        if isBackblaze { return "Backblaze" }
        guard let server, !server.isEmpty else { return "Glaze server" }
        return URL(string: server)?.host ?? server
    }

    /// When it last finished, without the verb (the row label says whether that is a backup or an upload).
    public func lastActivityText(now: Date) -> String {
        guard lastProtectedAt != nil else { return "Not finished yet" }
        let text = lastBackupText(now: now).replacingOccurrences(of: "Backed up ", with: "")
        return text.prefix(1).uppercased() + text.dropFirst()
    }

    /// Whether `path` is also covered by one of `others`: "Also in Home NAS" when one holds all of
    /// it, "Partly in Home NAS" when one holds something inside it.
    public static func overlap(of path: String, in others: [BackupStatus]) -> String? {
        let whole = others.filter { o in o.sources.contains { CanonicalPath.contains(root: $0, path: path) } }
        if !whole.isEmpty { return "Also in " + whole.map(\.displayName).joined(separator: ", ") }
        let part = others.filter { o in o.sources.contains { CanonicalPath.contains(root: path, path: $0) } }
        if !part.isEmpty { return "Partly in " + part.map(\.displayName).joined(separator: ", ") }
        return nil
    }

    public init(name: String, registered: Bool? = true, server: String? = nil,
                destination: String? = "glaze", recovery: String? = "ready",
                sources: [String] = [], files: Int = 0, uploaded: Int = 0, pending: Int = 0,
                rejected: Int = 0, lastBackupAt: Double? = nil, lastCompletePassAt: Double? = nil,
                absentSources: [AbsentSource] = [], health: [HealthProblem] = [],
                label: String? = nil, account: String? = nil) {
        self.label = label; self.account = account
        self.name = name; self.registered = registered; self.server = server
        self.destination = destination; self.recovery = recovery; self.sources = sources
        self.files = files; self.uploaded = uploaded; self.pending = pending
        self.rejected = rejected; self.lastBackupAt = lastBackupAt
        self.lastCompletePassAt = lastCompletePassAt; self.absentSources = absentSources; self.health = health
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? "default"
        registered = try c.decodeIfPresent(Bool.self, forKey: .registered)
        server = try c.decodeIfPresent(String.self, forKey: .server)
        destination = try c.decodeIfPresent(String.self, forKey: .destination)
        recovery = try c.decodeIfPresent(String.self, forKey: .recovery)
        sources = try c.decodeIfPresent([String].self, forKey: .sources) ?? []
        files = try c.decodeIfPresent(Int.self, forKey: .files) ?? 0
        uploaded = try c.decodeIfPresent(Int.self, forKey: .uploaded) ?? 0
        pending = try c.decodeIfPresent(Int.self, forKey: .pending) ?? 0
        rejected = try c.decodeIfPresent(Int.self, forKey: .rejected) ?? 0
        lastBackupAt = try c.decodeIfPresent(Double.self, forKey: .lastBackupAt)
        lastCompletePassAt = try c.decodeIfPresent(Double.self, forKey: .lastCompletePassAt)
        absentSources = try c.decodeIfPresent([AbsentSource].self, forKey: .absentSources) ?? []
        health = try c.decodeIfPresent([HealthProblem].self, forKey: .health) ?? []
        label = try c.decodeIfPresent(String.self, forKey: .label)
        account = try c.decodeIfPresent(String.self, forKey: .account)
    }

    public var isRegistered: Bool { registered != false && !health.contains { $0.kind == .notSetUp } }
    public var isBackblaze: Bool { destination == "backblaze" }
    /// When the Mac was last known to be fully backed up: the engine's last complete pass when it
    /// reports one, else the last upload (older engines).
    public var lastProtectedAt: Double? { lastCompletePassAt ?? lastBackupAt }
    public var lastBackupDate: Date? { lastProtectedAt.map { Date(timeIntervalSince1970: $0) } }
    /// Registered but never told which folders to back up (setup was interrupted).
    public var hasNoSources: Bool { sources.isEmpty }
    /// Files Glaze can't read: macOS needs Full Disk Access granted.
    public var hasPermissionProblem: Bool { health.contains(where: \.isFullDiskAccess) }
    public var isMoved: Bool { health.contains(where: \.isMoved) }

    /// "No completed backup recorded" is progress, not a fault, while files are waiting or a
    /// backup is running (the engine will stop emitting it; this keeps working either way).
    public func isFirstBackupInProgress(daemonWorking: Bool) -> Bool {
        lastProtectedAt == nil && (pending > 0 || daemonWorking) && health.contains(where: \.isNoCompletedBackup)
    }

    /// Problems to show. `daemonWorking`: whether the daemon is scanning or uploading right now.
    public func activeProblems(daemonWorking: Bool) -> [HealthProblem] {
        let firstBackup = pending > 0 || daemonWorking
        return health.filter { $0.isProblem && !($0.isNoCompletedBackup && firstBackup && lastProtectedAt == nil) }
    }
    public var problems: [HealthProblem] { activeProblems(daemonWorking: false) }
}
