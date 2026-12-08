import Foundation

/// Output of `bzclient status --all --json` (docs/approach/macos-app.md).
/// Lenient on purpose: unknown fields are ignored and optional fields may be missing.
public struct StatusReport: Codable, Equatable {
    public var v: Int?
    public var daemon: DaemonInfo?
    public var backups: [BackupStatus]

    public init(v: Int? = 1, daemon: DaemonInfo? = nil, backups: [BackupStatus] = []) {
        self.v = v
        self.daemon = daemon
        self.backups = backups
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        v = try c.decodeIfPresent(Int.self, forKey: .v)
        daemon = try c.decodeIfPresent(DaemonInfo.self, forKey: .daemon)
        backups = try c.decodeIfPresent([BackupStatus].self, forKey: .backups) ?? []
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

    public init(running: Bool? = true, pid: Int? = nil, state: String? = "idle",
                paused: Bool? = false, startedAt: Double? = nil, lastError: String? = nil) {
        self.running = running; self.pid = pid; self.state = state
        self.paused = paused; self.startedAt = startedAt; self.lastError = lastError
    }

    public var isPaused: Bool { paused == true || state == "paused" }
    public var isStopped: Bool { running == false || state == "stopped" }
    public var isWorking: Bool { state == "scanning" || state == "uploading" }
}

public struct HealthProblem: Codable, Equatable {
    public var condition: String
    public var detail: String?

    public init(condition: String, detail: String? = nil) {
        self.condition = condition; self.detail = detail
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

    /// Every condition in bzengine's HEALTH_CONDITIONS, classified; unknown future ones are problems.
    public var kind: Kind {
        switch condition {
        case "pending": return .progress
        case "unverified": return .informational
        // The engine reports `catalog` only when publication is overdue.
        case "unregistered": return .notSetUp
        // stale, rejected, unreadable (Full Disk Access), drives, recovery, and anything unknown.
        default: return .problem
        }
    }

    public var isProblem: Bool { kind == .problem }

    public var text: String {
        if condition == "recovery" { return "Recovery key not set up" }
        if condition == "catalog", (detail ?? "").isEmpty { return "Recovery catalog not published" }
        if let d = detail, !d.isEmpty { return d }
        return condition.replacingOccurrences(of: "_", with: " ")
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
    public var health: [HealthProblem]

    public var id: String { name }

    public init(name: String, registered: Bool? = true, server: String? = nil,
                destination: String? = "glaze", recovery: String? = "ready",
                sources: [String] = [], files: Int = 0, uploaded: Int = 0, pending: Int = 0,
                rejected: Int = 0, lastBackupAt: Double? = nil, health: [HealthProblem] = []) {
        self.name = name; self.registered = registered; self.server = server
        self.destination = destination; self.recovery = recovery; self.sources = sources
        self.files = files; self.uploaded = uploaded; self.pending = pending
        self.rejected = rejected; self.lastBackupAt = lastBackupAt; self.health = health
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
        health = try c.decodeIfPresent([HealthProblem].self, forKey: .health) ?? []
    }

    public var isRegistered: Bool { registered != false && !health.contains { $0.kind == .notSetUp } }
    public var isBackblaze: Bool { destination == "backblaze" }
    public var lastBackupDate: Date? { lastBackupAt.map { Date(timeIntervalSince1970: $0) } }
    /// Files Glaze can't read: macOS needs Full Disk Access granted.
    public var hasPermissionProblem: Bool {
        health.contains { h in
            if h.condition == "unreadable" { return true }
            let d = (h.detail ?? "").lowercased()
            return d.contains("permission") || d.contains("operation not permitted")
        }
    }
    public var problems: [HealthProblem] { health.filter(\.isProblem) }
}
