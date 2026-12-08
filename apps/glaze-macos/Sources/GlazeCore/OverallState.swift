import Foundation

/// The one-glance answer to "am I protected?".
public enum OverallState: Equatable {
    case backedUp(lastBackupAt: Date?)
    case backingUp(filesLeft: Int)
    case paused
    /// Every upload is to Backblaze, where restore is unverified: never show the green state.
    case uploadedToBackblaze(lastUploadAt: Date?)
    case needsFullDiskAccess
    case needsAttention(String)
    case notSetUp
    case daemonStopped

    /// - Parameters:
    ///   - report: the last successfully decoded status.
    ///   - fetchError: why the last refresh failed (binary missing, bad output, ...).
    public static func derive(report: StatusReport?, fetchError: String? = nil) -> OverallState {
        if let e = fetchError { return .needsAttention(e) }
        guard let report else { return .notSetUp }
        let active = report.backups.filter(\.isRegistered)
        if active.isEmpty { return .notSetUp }

        let daemon = report.daemon
        if daemon?.isStopped == true { return .daemonStopped }
        if daemon?.isPaused == true { return .paused }

        if active.contains(where: \.hasPermissionProblem) { return .needsFullDiskAccess }

        let problems = active.flatMap(\.problems)
        if let first = problems.first {
            let extra = problems.count - 1
            return .needsAttention(extra > 0 ? "\(first.text) (and \(extra) more)" : first.text)
        }
        if let err = daemon?.lastError, !err.isEmpty { return .needsAttention(err) }

        if daemon?.isWorking == true {
            return .backingUp(filesLeft: active.reduce(0) { $0 + $1.pending })
        }
        // Green only if a glaze-destination backup has uploaded; Backblaze restore is unverified.
        let backblaze = active.filter(\.isBackblaze)
        if !backblaze.isEmpty && !active.contains(where: { !$0.isBackblaze && $0.lastBackupAt != nil }) {
            let at = backblaze.compactMap(\.lastBackupAt).max().map { Date(timeIntervalSince1970: $0) }
            return .uploadedToBackblaze(lastUploadAt: at)
        }
        let last = active.compactMap(\.lastBackupAt).max().map { Date(timeIntervalSince1970: $0) }
        return .backedUp(lastBackupAt: last)
    }
}
