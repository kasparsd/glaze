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

    public static let none = MenuActions(backUpNow: {}, togglePause: {}, restoreFile: {},
                                         openLogs: {}, openPrivacySettings: {}, openSetup: {}, quit: {})

    @MainActor
    public static func live(store: StatusStore, openSetup: @escaping () -> Void = {}) -> MenuActions {
        MenuActions(
            backUpNow: { Task { await store.backUpNow() } },
            togglePause: { Task { await store.togglePause() } },
            restoreFile: { RestoreFlow.run(store: store) },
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
        let candidates = ["daemon.log", "bzclient.log", "logs"].map { d.appendingPathComponent($0) }
        let target = candidates.first { fm.fileExists(atPath: $0.path) } ?? d
        NSWorkspace.shared.open(target)
    }

    @MainActor
    static func takeOverFlow(store: StatusStore, backup: String) {
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.messageText = "Take over this backup?"
        a.informativeText = "“\(backup)” belongs to another Mac. Taking it over makes this Mac the one that backs up to it."
        a.addButton(withTitle: "Take Over")
        a.addButton(withTitle: "Cancel")
        guard a.runModal() == .alertFirstButtonReturn else { return }
        Task { await store.takeOver(backup: backup) }
    }
}

// MARK: - Restore

/// A file the user wants back. `backup` is nil when the picker can't say which backup it lives in
/// (the open panel picks a path on disk); a browser of backed-up files will fill it in.
public struct RestoreItem: Equatable {
    public var path: String
    public var backup: String?
    public init(path: String, backup: String? = nil) { self.path = path; self.backup = backup }
}

/// Where the file to restore comes from. Today: an open panel over the live file system.
/// Later: a browser of backed-up files (including deleted ones and older versions), backed by
/// `bzclient ls --backup N --json`, returning the backup it listed. Only this protocol changes.
public protocol RestoreFilePicking {
    @MainActor func pickFile(backups: [BackupStatus]) -> RestoreItem?
}

public struct OpenPanelRestorePicker: RestoreFilePicking {
    public init() {}
    @MainActor public func pickFile(backups: [BackupStatus]) -> RestoreItem? {
        let open = NSOpenPanel()
        open.title = "Restore a File"
        open.message = "Choose the file you want to get back."
        open.prompt = "Choose"
        open.canChooseFiles = true
        open.canChooseDirectories = false
        open.allowsMultipleSelection = false
        open.showsHiddenFiles = false
        guard open.runModal() == .OK, let url = open.url else { return nil }
        return RestoreItem(path: url.path)
    }
}

public enum RestoreFlow {
    /// Pick a file, work out which backup holds it (asking if that's unclear), pick a destination,
    /// run `bzclient --backup <name> restore <path> --to <dest>`, and show bzclient's own error text if it fails.
    @MainActor
    public static func run(store: StatusStore, picker: RestoreFilePicking = OpenPanelRestorePicker()) {
        NSApp.activate(ignoringOtherApps: true)
        let backups = store.registeredBackups
        guard !store.glazeBackups.isEmpty else {
            alert("Restore isn't available yet",
                  backups.isEmpty ? "There is no backup to restore from."
                                  : "Restoring from Backblaze uploads isn't verified yet. Use the Backblaze app to restore files.")
            return
        }
        guard let item = picker.pickFile(backups: backups) else { return }

        let backup: String
        if let b = item.backup { backup = b } else {
            switch RestorePlanner.plan(path: item.path, backups: backups) {
            case .backup(let name): backup = name
            case .ask(let names):
                guard let name = BackupChooser.choose(
                    names: names, title: "Which backup is it in?",
                    message: "Glaze can't tell which backup holds “\((item.path as NSString).lastPathComponent)”.") else { return }
                backup = name
            case .unavailable: return
            }
        }

        let save = NSSavePanel()
        save.title = "Save Restored File"
        save.message = "Where should the restored copy go?"
        save.nameFieldStringValue = (item.path as NSString).lastPathComponent
        save.directoryURL = FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first
        guard save.runModal() == .OK, let dest = save.url else { return }
        Task {
            let outcome = await store.restore(path: item.path, to: dest.path, backup: backup)
            if let outcome, outcome.isError {
                alert("Couldn't restore “\((item.path as NSString).lastPathComponent)”", outcome.text)
            }
        }
    }

    @MainActor static func alert(_ title: String, _ text: String) {
        let a = NSAlert()
        a.messageText = title
        a.informativeText = text
        a.alertStyle = .warning
        a.addButton(withTitle: "OK")
        a.runModal()
    }
}

/// "Which backup?" for the rare Mac with more than one.
public enum BackupChooser {
    @MainActor
    public static func choose(names: [String], title: String, message: String) -> String? {
        if names.count == 1 { return names[0] }
        NSApp.activate(ignoringOtherApps: true)
        let a = NSAlert()
        a.messageText = title
        a.informativeText = message
        let popup = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 260, height: 26), pullsDown: false)
        popup.addItems(withTitles: names)
        a.accessoryView = popup
        a.addButton(withTitle: "Choose")
        a.addButton(withTitle: "Cancel")
        return a.runModal() == .alertFirstButtonReturn ? popup.titleOfSelectedItem : nil
    }
}

/// The prompt shown when the setup window is closed before the recovery key is confirmed.
public enum RecoveryKeyPrompt {
    public static func makeAlert() -> NSAlert {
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
