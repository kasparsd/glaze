import SwiftUI
import AppKit
import GlazeCore
import GlazeUI
import GlazeUpdater

@main
struct GlazeApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @StateObject private var store: StatusStore
    @StateObject private var updates: UpdateController
    @StateObject private var license: LicenseController
    private let actions: MenuActions

    init() {
        NSApplication.shared.setActivationPolicy(.accessory) // LSUIElement behaviour: no Dock icon
        let s = StatusStore.live()
        // The first launch of a new build: Settings › Updates and the menu say what changed.
        let build = LaunchHistory.currentBuild()
        let updatedFrom = build.flatMap { LaunchHistory().recordLaunch(build: $0, version: AppVersion.short() ?? $0) }
        let u = SparkleUpdaterBackend.makeController(updatedFrom: updatedFrom.map { $0.version ?? $0.build })
        _store = StateObject(wrappedValue: s)
        _updates = StateObject(wrappedValue: u)
        let l = LicenseController(storage: FileLicenseStorage(), refresher: HTTPLicenseRefresher())
        _license = StateObject(wrappedValue: l)
        actions = MenuActions.live(store: s)
        Task { @MainActor in
            // In a bundle, a daemon still running an older engine (it started before an update)
            // is restarted on the bundled bzclient.
            s.start()
            u.start()
            l.start()
            // A glaze://license link is added at once when no license counts; with a supporter or ended
            // license stored it fills the field in Settings › License and waits for Add License.
            AppDelegate.handleURL = { url in
                if l.receive(url: url) { AppDelegate.showSettings() }
            }
            // A Mac that stays on for weeks: look again once a day (the controller decides if a refresh is due).
            Task { @MainActor in
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 24 * 3600 * 1_000_000_000)
                    await l.refreshIfDue()
                }
            }
            if build != nil { await s.restartDaemonIfOutdated(appWasUpdated: updatedFrom != nil) }
        }
    }

    var body: some Scene {
        MenuBarExtra {
            MenuHost(store: store, updates: updates, license: license, actions: actions)
        } label: {
            MenuBarLabelHost(store: store, updates: updates, license: license)
        }
        .menuBarExtraStyle(.menu)

        // A `Window`, not the `Settings` scene: that one forces the preference-tabs title bar (centred
        // title, toolbar items on a row of their own) onto a sidebar window. A `Window` gets the system's
        // full-height sidebar. `SettingsCommands` keeps Settings… and ⌘, (HIG: Settings).
        Window("Glaze Settings", id: SettingsView.windowID) {
            SettingsView(store: store, updates: updates, license: license)
                .task { await store.refresh() }
                .showsInDock()
        }
        .windowResizability(.contentSize)
        .handlesExternalEvents(matching: [])
        .commands { SettingsCommands() }

        // No window takes a glaze:// link: without this SwiftUI opens the first window scene to
        // receive one. The AppDelegate hands links to the license controller instead.
        Window("Set Up Glaze", id: SetupWindow.id) {
            SetupWindow(store: store) { SetupCoordinator.live(store: store) }
                .showsInDock()
        }
        .windowResizability(.contentSize)
        .handlesExternalEvents(matching: [])

        Window("Restore Files", id: "restore") {
            RestoreWindow(store: store)
                .showsInDock()
        }
        .defaultSize(width: 860, height: 560)
        .handlesExternalEvents(matching: [])
    }
}

/// Opening Glaze again while it runs shows Settings: there is no Dock icon, and the menu bar extra
/// may be hidden for lack of room (HIG: The menu bar).
final class AppDelegate: NSObject, NSApplicationDelegate {
    /// Set by the menu bar label, which has SwiftUI's way to open a window. A request made before
    /// then (a link that launched the app) waits in `settingsWaiting` and runs once it is set.
    @MainActor static var openSettings: (() -> Void)? {
        didSet {
            guard let openSettings, settingsWaiting else { return }
            settingsWaiting = false
            openSettings()
        }
    }
    @MainActor private static var settingsWaiting = false

    /// Shows Settings now, or as soon as the menu bar label can.
    @MainActor static func showSettings() {
        if let openSettings { openSettings() } else { settingsWaiting = true }
    }
    /// Set at launch: hands a `glaze://license?token=…` link to the license controller. A link that
    /// launched the app can arrive before this is set; it waits in `waitingURLs` until then.
    @MainActor static var handleURL: ((URL) -> Void)? {
        didSet {
            guard let handleURL else { return }
            let waiting = waitingURLs
            waitingURLs = []
            waiting.forEach(handleURL)
        }
    }
    @MainActor private static var waitingURLs: [URL] = []

    @MainActor
    func application(_ application: NSApplication, open urls: [URL]) {
        guard let handle = Self.handleURL else { Self.waitingURLs += urls; return }
        urls.forEach(handle)
    }

    @MainActor
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        guard let open = Self.openSettings else { return true }
        open()
        return false
    }
}

/// The app menu's Settings… item, which the `Settings` scene would otherwise provide.
struct SettingsCommands: Commands {
    @Environment(\.openWindow) private var openWindow

    var body: some Commands {
        CommandGroup(replacing: .appSettings) {
            Button("Settings…") { openWindow(id: SettingsView.windowID) }
                .keyboardShortcut(",")
        }
    }
}

/// The menu, with the actions that need a window.
struct MenuHost: View {
    @ObservedObject var store: StatusStore
    let updates: UpdateController
    @ObservedObject var license: LicenseController
    let actions: MenuActions
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        MenuView(store: store, actions: windowActions(), updates: updates, license: license)
    }

    private func windowActions() -> MenuActions {
        var a = actions
        a.openSettings = {
            NSApp.activate(ignoringOtherApps: true)
            openWindow(id: SettingsView.windowID)
        }
        a.openSetup = {
            if store.setupRequest == nil { store.requestSetup(.start) }
            NSApp.activate(ignoringOtherApps: true)
            openWindow(id: SetupWindow.id)
        }
        a.restoreFile = {
            NSApp.activate(ignoringOtherApps: true)
            openWindow(id: "restore")
        }
        return a
    }
}

/// Hosts the restore browser. The model lives as long as the window; the status feeds it the
/// backups and their folders.
struct RestoreWindow: View {
    @ObservedObject var store: StatusStore
    @StateObject private var model: RestoreBrowserModel

    init(store: StatusStore) {
        self.store = store
        _model = StateObject(wrappedValue: store.makeRestoreBrowser())
    }

    var body: some View {
        RestoreBrowserView(model: model, backups: store.registeredBackups)
            .onAppear { model.configure(backups: store.registeredBackups) }
            .onChange(of: store.report) { _ in model.configure(backups: store.registeredBackups) }
    }
}

struct MenuBarLabelHost: View {
    @ObservedObject var store: StatusStore
    @ObservedObject var updates: UpdateController
    @ObservedObject var license: LicenseController
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        MenuBarLabel(store: store, openSettings: openSettings) {
            NSApp.activate(ignoringOtherApps: true)
            openWindow(id: SetupWindow.id)
        }
        // Settings › Updates is where updates are shown: the menu's update items and a
        // critical update ask for it, and the pane selects itself.
        .onChange(of: updates.focusRequests) { _ in openSettings() }
        // Settings › License: the menu's Unregistered item asks for it.
        .onChange(of: license.focusRequests) { _ in openSettings() }
    }

    private func openSettings() {
        NSApp.activate(ignoringOtherApps: true)
        openWindow(id: SettingsView.windowID)
    }
}

/// The menu bar icon. Its `.task` runs at launch: with no backup yet, open setup.
struct MenuBarLabel: View {
    @ObservedObject var store: StatusStore
    let openSettings: () -> Void
    let openSetup: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var isBackingUp: Bool { if case .backingUp = store.overall { return true } else { return false } }

    var body: some View {
        // The muffin as a template image, with a badge per state: the system tints it for light and
        // dark menu bars, and status never relies on colour (MenuBarIcon).
        Image(nsImage: MenuBarIcon.image(for: store.overall))
            .glazeActivityPulse(isBackingUp, reduceMotion: reduceMotion)
            .accessibilityLabel(store.overall.accessibilityLabel)
            // Poll faster while a menu is open. A system menu has no window to watch.
            .onReceive(NotificationCenter.default.publisher(for: NSMenu.didBeginTrackingNotification)) { _ in
                store.setMenuVisible(true)
            }
            .onReceive(NotificationCenter.default.publisher(for: NSMenu.didEndTrackingNotification)) { _ in
                store.setMenuVisible(false)
            }
            .task {
                AppDelegate.openSettings = openSettings
                await store.refresh()
                // Nothing set up, or setup was interrupted: open setup.
                var open = store.overall == .notSetUp
                if case .needsSetupFinish = store.overall { open = true }
                if open {
                    store.requestSetup(.start)
                    openSetup()
                }
            }
    }
}
