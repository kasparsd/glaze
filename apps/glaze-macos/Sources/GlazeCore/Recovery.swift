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
    /// The engine's note about this key (for example, the catalog republish is still pending).
    public var warning: String?

    public init(key: String, backup: String, origin: Origin, warning: String? = nil) {
        self.key = key; self.backup = backup; self.origin = origin; self.warning = warning
    }

    /// Never print the key by accident (logs, assertion messages, `dump`).
    public var debugDescription: String { "PendingRecoveryKey(backup: \(backup), key: <hidden>)" }
}

extension PendingRecoveryKey: CustomDebugStringConvertible, CustomStringConvertible {
    public var description: String { debugDescription }
}

/// What `bzclient recovery setup --json` printed.
public struct NewRecoveryKey: Equatable {
    public var key: String
    /// Earlier recovery keys that no longer work.
    public var retiredKeys: Int
    /// False while the republish of the encrypted catalog is pending: the key is valid, and the next
    /// backup pass retries the republish.
    public var catalogPublished: Bool
    /// What the user should know, in the engine's words (nil when there is nothing to say).
    public var warning: String?
}

public enum RecoveryKeyParser {
    private struct Payload: Decodable {
        var recoveryKey: String?
        var retiredKeys: Int?
        var catalogPublished: Bool?
        var warning: String?
    }

    /// Decodes the one JSON line `recovery setup --json` prints. Lines around it (a log line on
    /// stdout, a trailing newline) are ignored; unknown fields too. Returns nil without a key.
    public static func parse(_ stdout: String) -> NewRecoveryKey? {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        let lines = stdout.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
        for line in lines.reversed() where line.hasPrefix("{") {
            guard let p = try? d.decode(Payload.self, from: Data(line.utf8)),
                  let key = p.recoveryKey, !key.isEmpty else { continue }
            let published = p.catalogPublished ?? true
            var warning = p.warning?.trimmingCharacters(in: .whitespacesAndNewlines)
            if warning?.isEmpty == true { warning = nil }
            if !published, warning == nil { warning = Strings.catalogRepublishPending }
            return NewRecoveryKey(key: key, retiredKeys: p.retiredKeys ?? 0, catalogPublished: published, warning: warning)
        }
        return nil
    }
}

/// Why setup is being opened. Set by the menu or Settings; read by Settings, which shows the sheet.
public enum SetupRequest: Equatable {
    /// Whatever needs doing: first-time setup, or finishing an interrupted one.
    case start
    /// A registered backup with no folders: resume at the folders step and start the service.
    case finishSetup(backup: String)
    /// Change the folders of an existing backup.
    case editFolders(backup: String)
    /// `bzclient --profile N recovery setup`, after a warning.
    case newRecoveryKey(backup: String)
    /// Show the key that was never confirmed.
    case showRecoveryKey
    /// Another backup beside the existing ones, optionally starting with one's folders.
    case addBackup(copyingFoldersFrom: String?)
    /// The Full Disk Access page on its own (the menu, when access is missing).
    case fullDiskAccess
}
