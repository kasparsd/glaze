import Foundation

/// The status lines of the menu bar menu, kept short: the headline (`OverallState.headline`), at most
/// one detail line, then one line per backup. Pure logic so the rules can be tested; `MenuView` draws it.
public struct MenuStatus: Equatable {
    /// One backup: "Name · Backed up 5 minutes ago", and any distinct problems under it.
    public struct Row: Equatable, Identifiable {
        public var id: String
        public var title: String
        public var problems: [String]
        public var absentDrives: [String]
    }

    /// A line under the headline, only when it says something the backup lines don't.
    public var detail: String?
    public var rows: [Row]

    public init(overall: OverallState, backups: [BackupStatus], daemonWorking: Bool, now: Date) {
        func problems(_ b: BackupStatus) -> [HealthProblem] { b.activeProblems(daemonWorking: daemonWorking) }

        // Conditions the headline already names are not repeated under the backup.
        func shown(_ b: BackupStatus) -> [String] {
            problems(b).filter { p in
                switch overall {
                case .needsFullDiskAccess where p.isFullDiskAccess: return false
                case .movedToAnotherMac where p.isMoved: return false
                default: return true
                }
            }.map { $0.text(backblaze: b.isBackblaze) }
        }

        var detail = Self.detail(overall, now: now)
        // "Needs attention" with the reason already under a backup: say it once, under the backup.
        if case .needsAttention(let reason) = overall,
           backups.contains(where: { b in shown(b).contains { reason.contains($0) } }) {
            detail = nil
        }
        self.detail = detail
        rows = backups.map { b in
            Row(id: b.name,
                title: "\(b.displayName) · \(Self.line(b, daemonWorking: daemonWorking, now: now))",
                problems: shown(b),
                absentDrives: b.absentDriveTexts)
        }
    }

    /// What the headline doesn't say. Nil when the backup lines already show it (last backup time,
    /// files waiting) or the headline is the whole story.
    static func detail(_ overall: OverallState, now: Date) -> String? {
        switch overall {
        case .backedUp, .uploadedToBackblaze, .backedUpAndUploaded, .needsFullDiskAccess, .daemonStopped:
            return nil
        case .backingUp(let n), .firstBackup(let n):
            return n > 0 ? nil : overall.detail(now: now) // the counts are on the backup lines
        case .paused, .movedToAnotherMac, .needsAttention, .notSetUp, .needsSetupFinish:
            return overall.detail(now: now)
        }
    }

    /// "Backed up 5 minutes ago", or progress while it runs: "Not backed up yet · 62% done".
    static func line(_ b: BackupStatus, daemonWorking: Bool, now: Date) -> String {
        var last = b.lastBackupText(now: now)
        if b.isBackblaze {
            last = last.replacingOccurrences(of: "Backed up", with: "Uploaded")
                .replacingOccurrences(of: "Not backed up yet", with: "Nothing uploaded yet")
        }
        if daemonWorking, b.pending > 0, b.files > 0 {
            return "\(last) · \(max(0, b.files - b.pending) * 100 / b.files)% done"
        }
        return [last, b.pendingText].compactMap { $0 }.joined(separator: " · ")
    }
}
