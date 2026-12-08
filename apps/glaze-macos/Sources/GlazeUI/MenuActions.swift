import AppKit
import GlazeCore

/// Side effects the menu can trigger. Closures so snapshots and tests can stub them.
public struct MenuActions {
    public var backUpNow: () -> Void
    public var togglePause: () -> Void
    public var restoreFile: () -> Void
    public var openLogs: () -> Void
    public var openPrivacySettings: () -> Void
    public var openSetup: () -> Void
    public var startService: () -> Void
    public var quit: () -> Void

    public init(backUpNow: @escaping () -> Void, togglePause: @escaping () -> Void,
                restoreFile: @escaping () -> Void, openLogs: @escaping () -> Void,
                openPrivacySettings: @escaping () -> Void = {},
                openSetup: @escaping () -> Void, startService: @escaping () -> Void = {}, quit: @escaping () -> Void) {
        self.backUpNow = backUpNow; self.togglePause = togglePause; self.restoreFile = restoreFile
        self.openLogs = openLogs; self.openPrivacySettings = openPrivacySettings; self.openSetup = openSetup; self.startService = startService; self.quit = quit
    }

    public static let none = MenuActions(backUpNow: {}, togglePause: {}, restoreFile: {},
                                         openLogs: {}, openPrivacySettings: {}, openSetup: {}, quit: {})

    @MainActor
    public static func live(store: StatusStore, openSetup: @escaping () -> Void = {}) -> MenuActions {
        MenuActions(
            backUpNow: { Task { await store.backUpNow() } },
            togglePause: { Task { await store.togglePause() } },
            restoreFile: { restoreFlow(store: store) },
            openLogs: { openLogs(dataDirectory: store.dataDirectory) },
            openPrivacySettings: { NSWorkspace.shared.open(Strings.privacySettingsURL) },
            openSetup: openSetup,
            startService: { Task { await store.startService() } },
            quit: { NSApp.terminate(nil) })
    }

    /// Pick the original path, then a destination, then `bzclient restore <path> --to <dest>`.
    @MainActor
    static func restoreFlow(store: StatusStore) {
        NSApp.activate(ignoringOtherApps: true)
        let open = NSOpenPanel()
        open.title = "Restore a File"
        open.message = "Choose the file you want to get back."
        open.prompt = "Choose"
        open.canChooseFiles = true
        open.canChooseDirectories = false
        open.allowsMultipleSelection = false
        open.showsHiddenFiles = false
        guard open.runModal() == .OK, let src = open.url else { return }

        let save = NSSavePanel()
        save.title = "Save Restored File"
        save.message = "Where should the restored copy go?"
        save.nameFieldStringValue = src.lastPathComponent
        save.directoryURL = FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first
        guard save.runModal() == .OK, let dest = save.url else { return }
        Task { await store.restore(path: src.path, to: dest.path) }
    }

    /// Opens the daemon log if there is one, else the data folder.
    @MainActor
    static func openLogs(dataDirectory d: URL) {
        let fm = FileManager.default
        let candidates = ["daemon.log", "bzclient.log", "logs"].map { d.appendingPathComponent($0) }
        let target = candidates.first { fm.fileExists(atPath: $0.path) } ?? d
        NSWorkspace.shared.open(target)
    }
}
