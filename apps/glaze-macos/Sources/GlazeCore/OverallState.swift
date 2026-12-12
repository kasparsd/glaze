import Foundation

/// The one-glance answer to "am I protected?".
public enum OverallState: Equatable {
    /// Every registered backup is a Glaze server and healthy. The only green state.
    case backedUp(lastBackupAt: Date?)
    case backingUp(filesLeft: Int)
    /// Nothing has finished uploading yet; the first pass is under way.
    case firstBackup(filesLeft: Int)
    case paused
    /// Every upload is to Backblaze: shown as uploaded, never as backed up, and never green.
    case uploadedToBackblaze(lastUploadAt: Date?)
    /// A Glaze server backup is healthy, and a Backblaze upload goes alongside it. Never green.
    case backedUpAndUploaded(lastBackupAt: Date?, lastUploadAt: Date?)
    case needsFullDiskAccess
    /// The backup was registered by another Mac.
    case movedToAnotherMac(backup: String)
    case needsAttention(String)
    case notSetUp
    /// Registered, but setup was interrupted before any folder was chosen.
    case needsSetupFinish(backup: String)
    case daemonStopped

    /// - Parameters:
    ///   - report: the last successfully decoded status.
    ///   - fetchError: why the last refresh failed (binary missing, bad output, ...).
    public static func derive(report: StatusReport?, fetchError: String? = nil) -> OverallState {
        if let e = fetchError { return .needsAttention(e) }
        guard let report else { return .notSetUp }
        let active = report.backups.filter(\.isRegistered)
        if active.isEmpty { return .notSetUp }

        // With no folders anywhere there is nothing to back up and a daemon has nothing to run. One
        // unfinished backup beside working ones is a problem to fix, not a reason to block the rest.
        if active.allSatisfy(\.hasNoSources) { return .needsSetupFinish(backup: active[0].name) }
        if let moved = active.first(where: \.isMoved) { return .movedToAnotherMac(backup: moved.name) }

        let daemon = report.daemon
        if daemon?.isStopped == true { return .daemonStopped }
        if daemon?.isPaused == true { return .paused }

        if active.contains(where: \.hasPermissionProblem) { return .needsFullDiskAccess }

        let working = daemon?.isWorking == true
        // With several backups, say which one has the problem.
        let problems = active.flatMap { b -> [String] in
            let texts = b.hasNoSources ? ["No folders chosen yet"]
                                       : b.problemTexts(daemonWorking: working)
            return active.count > 1 ? texts.map { "\(b.displayName): \($0)" } : texts
        }
        if let first = problems.first {
            let extra = problems.count - 1
            return .needsAttention(extra > 0 ? "\(first) (and \(extra) more)" : first)
        }
        if let err = daemon?.lastError, !err.isEmpty { return .needsAttention(err) }

        let pending = active.reduce(0) { $0 + $1.pending }
        let firstBackup = active.contains {
            $0.lastProtectedAt == nil && ($0.pending > 0 || $0.isFirstBackupInProgress(daemonWorking: working))
        }
        if firstBackup { return .firstBackup(filesLeft: pending) }
        if working { return .backingUp(filesLeft: pending) }

        let glaze = active.filter { !$0.isBackblaze }
        let backblaze = active.filter(\.isBackblaze)
        func latest(_ list: [BackupStatus]) -> Date? {
            list.compactMap(\.lastProtectedAt).max().map { Date(timeIntervalSince1970: $0) }
        }
        // A Glaze backup that has never completed isn't "backed up", whatever sits beside it.
        if glaze.contains(where: { $0.lastProtectedAt == nil }) { return .firstBackup(filesLeft: pending) }
        // Green only when every registered backup is a Glaze destination (a Backblaze upload is "uploaded", never "backed up").
        if backblaze.isEmpty { return .backedUp(lastBackupAt: latest(glaze)) }
        if glaze.isEmpty { return .uploadedToBackblaze(lastUploadAt: latest(backblaze)) }
        return .backedUpAndUploaded(lastBackupAt: latest(glaze), lastUploadAt: latest(backblaze))
    }
}
