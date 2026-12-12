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
        actions = MenuActions.live(store: s)
        Task { @MainActor in
            // In a bundle, a daemon still running an older engine (it started before an update)
            // is restarted on the bundled bzclient.
            s.start()
            u.start()
            if build != nil { await s.restartDaemonIfOutdated(appWasUpdated: updatedFrom != nil) }
        }
    }

    var body: some Scene {
        MenuBarExtra {
            MenuHost(store: store, updates: updates, actions: actions)
        } label: {
            MenuBarLabelHost(store: store, updates: updates)
        }
        .menuBarExtraStyle(.menu)

        Settings {
            SettingsView(store: store, updates: updates)
                .task { await store.refresh() }
        }

        Window("Set Up Glaze", id: SetupWindow.id) {
            SetupWindow(store: store) { SetupCoordinator.live(store: store) }
        }
        .windowResizability(.contentSize)

        Window("Restore Files", id: "restore") {
            RestoreWindow(store: store)
        }
        .defaultSize(width: 860, height: 560)
    }
}

/// Opening Glaze again while it runs shows Settings: there is no Dock icon, and the menu bar extra
/// may be hidden for lack of room (HIG: The menu bar).
final class AppDelegate: NSObject, NSApplicationDelegate {
    /// Set by the menu bar label, which has SwiftUI's way to open Settings.
    @MainActor static var openSettings: (() -> Void)?

    @MainActor
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        guard let open = Self.openSettings else { return true }
        open()
        return false
    }
}

/// Hands `open` an action that shows Settings, which macOS 14 only offers through the environment.
struct SettingsOpener<Content: View>: View {
    @ViewBuilder let content: (_ openSettings: @escaping () -> Void) -> Content

    var body: some View {
        if #available(macOS 14.0, *) {
            ModernSettingsOpener(content: content)
        } else {
            // macOS 13 has no `openSettings`; this is the action the app menu's Settings item sends.
            content {
                NSApp.activate(ignoringOtherApps: true)
                NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)
            }
        }
    }
}

@available(macOS 14.0, *)
private struct ModernSettingsOpener<Content: View>: View {
    let content: (_ openSettings: @escaping () -> Void) -> Content
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        content {
            NSApp.activate(ignoringOtherApps: true)
            openSettings()
        }
    }
}

/// The menu, with the actions that need a window.
struct MenuHost: View {
    @ObservedObject var store: StatusStore
    let updates: UpdateController
    let actions: MenuActions
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        SettingsOpener { openSettings in
            MenuView(store: store, actions: windowActions(openSettings), updates: updates)
        }
    }

    private func windowActions(_ openSettings: @escaping () -> Void) -> MenuActions {
        var a = actions
        a.openSettings = openSettings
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
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        SettingsOpener { openSettings in
            MenuBarLabel(store: store, openSettings: openSettings) {
                NSApp.activate(ignoringOtherApps: true)
                openWindow(id: SetupWindow.id)
            }
            // Settings › Updates is where updates are shown: the menu's update items and a
            // critical update ask for it, and the pane selects itself.
            .onChange(of: updates.focusRequests) { _ in openSettings() }
        }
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
        // A plain SF Symbol is rendered as a template image: the system tints it for light/dark
        // menu bars and wallpapers. Each state has its own shape, so status never relies on colour.
        Image(systemName: store.overall.symbolName)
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
