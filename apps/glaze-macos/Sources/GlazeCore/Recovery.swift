import Foundation

/// A recovery key the user hasn't confirmed saving. Held in memory only, for the life of the app:
/// it is never written to disk or logged by Glaze.
public struct PendingRecoveryKey: Equatable {
    public enum Origin: Equatable {
        /// Handed out at registration, before the folders step.
        case setup
        /// From `recovery setup`; the previous key no longer works.
        case rotation
    }
    public var key: String
    public var backup: String
    public var origin: Origin

    public init(key: String, backup: String, origin: Origin) {
        self.key = key; self.backup = backup; self.origin = origin
    }

    /// Never print the key by accident (logs, assertion messages, `dump`).
    public var debugDescription: String { "PendingRecoveryKey(backup: \(backup), key: <hidden>)" }
}

extension PendingRecoveryKey: CustomDebugStringConvertible, CustomStringConvertible {
    public var description: String { debugDescription }
}

public enum RecoveryKeyParser {
    /// Finds the key in `bzclient recovery setup` output: a line of dash-separated groups of
    /// letters and digits (`ABCD-EFGH-…`). Surrounding prose, blank lines and extra lines such as
    /// "data key rotated: …" are ignored, so rewording the text around the key doesn't break us.
    public static func parse(_ stdout: String) -> String? {
        for raw in stdout.split(whereSeparator: \.isNewline) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            let groups = line.split(separator: "-", omittingEmptySubsequences: false)
            guard groups.count >= 4,
                  groups.allSatisfy({ !$0.isEmpty && $0.count <= 8 && $0.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber) } })
            else { continue }
            return line
        }
        return nil
    }
}

/// Why the setup window is being opened. Set by the menu; read by the setup window.
public enum SetupRequest: Equatable {
    /// A registered backup with no folders: resume at the folders step and start the service.
    case finishSetup(backup: String)
    /// Change the folders of an existing backup.
    case editFolders(backup: String)
    /// `bzclient --backup N recovery setup`, after a warning.
    case newRecoveryKey(backup: String)
    /// Show the key that was never confirmed.
    case showRecoveryKey
}
