import Foundation

/// Human wording. Everything the user reads is built here so it can be tested.
public enum Strings {
    public static let backblazeNote = "Running alongside Backblaze (verification pending)"
    public static let signinCommand = "bzclient signin"
    public static let privacySettingsURL = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")!
    public static let fullDiskAccessHint = "Add Glaze (and bzclient) in Full Disk Access, then click Back Up Now."
    public static let backblazeStillProtects = "Backblaze app still protects this Mac"
    public static let serviceCommand = "bzclient service install"

    public static func plural(_ n: Int, _ one: String, _ many: String) -> String {
        "\(n) \(n == 1 ? one : many)"
    }

    /// "just now", "5 minutes ago", "yesterday", "3 days ago"...
    public static func relativeTime(from date: Date, now: Date = Date()) -> String {
        let s = Int(now.timeIntervalSince(date))
        if s < 60 { return "just now" }
        let m = s / 60
        if m < 60 { return m == 1 ? "1 minute ago" : "\(m) minutes ago" }
        let h = m / 60
        if h < 24 { return h == 1 ? "1 hour ago" : "\(h) hours ago" }
        let d = h / 24
        if d == 1 { return "yesterday" }
        if d < 30 { return "\(d) days ago" }
        let mo = d / 30
        if mo < 12 { return mo == 1 ? "1 month ago" : "\(mo) months ago" }
        let y = d / 365
        return y <= 1 ? "1 year ago" : "\(y) years ago"
    }

    public static func lastBackup(_ date: Date?, now: Date = Date()) -> String {
        guard let date else { return "Not backed up yet" }
        return "Backed up \(relativeTime(from: date, now: now))"
    }

    public static func filesLeft(_ n: Int) -> String { plural(n, "file", "files") + " left" }
}

public extension OverallState {
    var headline: String {
        switch self {
        case .backedUp: return "Your files are backed up"
        case .backingUp: return "Backing up…"
        case .paused: return "Backups are paused"
        case .uploadedToBackblaze: return "Uploaded to Backblaze"
        case .needsFullDiskAccess: return "Glaze needs Full Disk Access"
        case .needsAttention: return "Needs attention"
        case .notSetUp: return "Glaze isn't set up yet"
        case .daemonStopped: return "Backups aren't running"
        }
    }

    func detail(now: Date = Date()) -> String {
        switch self {
        case .backedUp(let d): return Strings.lastBackup(d, now: now)
        case .backingUp(let n): return n > 0 ? "Backing up — \(Strings.filesLeft(n))" : "Backing up — looking for changes"
        case .paused: return "Resume to keep your files protected"
        case .uploadedToBackblaze(let d):
            let when = d.map { "Uploaded \(Strings.relativeTime(from: $0, now: now))" } ?? "Nothing uploaded yet"
            return "\(when) · \(Strings.backblazeStillProtects)"
        case .needsFullDiskAccess: return "Some of your files can't be read yet"
        case .needsAttention(let reason): return reason
        case .notSetUp: return "Sign in to start your first backup"
        case .daemonStopped: return "The background service has stopped"
        }
    }

    /// SF Symbol. Each state has its own shape so status never relies on colour alone.
    var symbolName: String {
        switch self {
        case .backedUp: return "checkmark.circle.fill"
        case .backingUp: return "arrow.up.circle.fill"
        case .paused: return "pause.circle.fill"
        case .uploadedToBackblaze: return "info.circle.fill"
        case .needsFullDiskAccess: return "lock.shield.fill"
        case .needsAttention: return "exclamationmark.triangle.fill"
        case .notSetUp: return "questionmark.circle.fill"
        case .daemonStopped: return "icloud.slash.fill"
        }
    }

    var accessibilityLabel: String { "Glaze, \(headline)" }
}

public extension BackupStatus {
    func lastBackupText(now: Date = Date()) -> String { Strings.lastBackup(lastBackupDate, now: now) }

    /// "45 files waiting" or nil.
    var pendingText: String? { pending > 0 ? Strings.plural(pending, "file", "files") + " waiting" : nil }

    var problemTexts: [String] { problems.map(\.text) }

    /// Shown only for Backblaze destinations. Never suggests quitting Backblaze.
    var destinationNote: String? { isBackblaze ? Strings.backblazeNote : nil }
}
