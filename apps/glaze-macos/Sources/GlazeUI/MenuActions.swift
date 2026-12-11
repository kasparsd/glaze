import AppKit
import GlazeCore

/// Side effects the menu can trigger. Closures so snapshots and tests can stub them.
public struct MenuActions {
    public var backUpNow: () -> Void
    public var togglePause: () -> Void
    public var restoreFile: () -> Void
    public var openLogs: () -> Void
    public var openPrivacySettings: () -> Void
    /// Opens the setup window. Menu items that want something specific set `store.setupRequest` first.
    public var openSetup: () -> Void
    /// Opens Settings. Set `store.selectedBackup` first to show a particular backup.
    public var openSettings: () -> Void = {}
    public var startService: () -> Void
    public var takeOver: (String) -> Void
    public var quit: () -> Void

    public init(backUpNow: @escaping () -> Void, togglePause: @escaping () -> Void,
                restoreFile: @escaping () -> Void, openLogs: @escaping () -> Void,
                openPrivacySettings: @escaping () -> Void = {},
                openSetup: @escaping () -> Void, startService: @escaping () -> Void = {},
                takeOver: @escaping (String) -> Void = { _ in }, quit: @escaping () -> Void) {
        self.backUpNow = backUpNow; self.togglePause = togglePause; self.restoreFile = restoreFile
        self.openLogs = openLogs; self.openPrivacySettings = openPrivacySettings; self.openSetup = openSetup
        self.startService = startService; self.takeOver = takeOver; self.quit = quit
    }

    public static var none: MenuActions { MenuActions(backUpNow: {}, togglePause: {}, restoreFile: {},
                                         openLogs: {}, openPrivacySettings: {}, openSetup: {}, quit: {}) }

    @MainActor
    public static func live(store: StatusStore, openSetup: @escaping () -> Void = {},
                            openRestore: @escaping () -> Void = {}) -> MenuActions {
        MenuActions(
            backUpNow: { Task { await store.backUpNow() } },
            togglePause: { Task { await store.togglePause() } },
            restoreFile: openRestore,
            openLogs: { openLogs(dataDirectory: store.dataDirectory) },
            openPrivacySettings: { NSWorkspace.shared.open(Strings.privacySettingsURL) },
            openSetup: openSetup,
            startService: { Task { await store.startService() } },
            takeOver: { name in takeOverFlow(store: store, backup: name) },
            quit: { NSApp.terminate(nil) })
    }

    /// Opens the daemon log if there is one, else the data folder.
    @MainActor
    static func openLogs(dataDirectory d: URL) {
        let fm = FileManager.default
        let candidates = ["logs/daemon.log", "logs"].map { d.appendingPathComponent($0) }
        let target = candidates.first { fm.fileExists(atPath: $0.path) } ?? d
        NSWorkspace.shared.open(target)
    }

    @MainActor
    static func takeOverFlow(store: StatusStore, backup: String) {
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.messageText = "Take over this backup?"
        let title = store.registeredBackups.first { $0.name == backup }?.displayName ?? backup
        a.informativeText = "“\(title)” belongs to another Mac. Taking it over makes this Mac the one that backs up to it."
        a.addButton(withTitle: "Take Over")
        a.addButton(withTitle: "Cancel")
        guard a.runModal() == .alertFirstButtonReturn else { return }
        Task { await store.takeOver(backup: backup) }
    }
}

// MARK: - Backups

/// "Which backup?" for the rare Mac with more than one.
public enum BackupChooser {
    /// The chosen backup's id.
    @MainActor
    public static func choose(backups: [BackupStatus], title: String, message: String) -> String? {
        if backups.count == 1 { return backups[0].name }
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.messageText = title
        a.informativeText = message
        let popup = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 260, height: 26), pullsDown: false)
        popup.addItems(withTitles: backups.map(\.displayName))
        a.accessoryView = popup
        a.addButton(withTitle: "Choose")
        a.addButton(withTitle: "Cancel")
        guard a.runModal() == .alertFirstButtonReturn, backups.indices.contains(popup.indexOfSelectedItem) else { return nil }
        return backups[popup.indexOfSelectedItem].name
    }
}

/// The prompt shown when the setup window is closed before the recovery key is confirmed.
public enum RecoveryKeyPrompt {
    @MainActor public static func makeAlert() -> NSAlert {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = Strings.recoveryKeyNotSavedTitle
        alert.informativeText = Strings.recoveryKeyNotSavedDetail
        alert.addButton(withTitle: "Show Key Again")
        alert.addButton(withTitle: "Close Anyway")
        return alert
    }

    /// True if the user chose "Show Key Again".
    @MainActor public static func userWantsToSeeKeyAgain() -> Bool {
        NSApp.activate(ignoringOtherApps: true)
        return makeAlert().runModal() == .alertFirstButtonReturn
    }
}
