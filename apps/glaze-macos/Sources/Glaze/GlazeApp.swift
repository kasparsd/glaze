import SwiftUI
import AppKit
import GlazeCore
import GlazeUI

@main
struct GlazeApp: App {
    @StateObject private var store: StatusStore
    private let actions: MenuActions

    init() {
        NSApplication.shared.setActivationPolicy(.accessory) // LSUIElement behaviour: no Dock icon
        let s = StatusStore.live()
        _store = StateObject(wrappedValue: s)
        actions = MenuActions.live(store: s)
        Task { @MainActor in s.start() }
    }

    var body: some Scene {
        MenuBarExtra {
            MenuHost(store: store, actions: actions)
        } label: {
            MenuBarLabel(store: store)
        }
        .menuBarExtraStyle(.window)

        Window("Set Up Glaze", id: "setup") {
            SetupWindow(store: store)
        }
        .windowResizability(.contentSize)

        Window("Restore Files", id: "restore") {
            RestoreWindow(store: store)
        }
        .defaultSize(width: 860, height: 560)

        Settings {
            SettingsWindow(store: store)
        }
    }
}

/// Settings asks the setup window to do the work (add a backup, change folders, new key).
struct SettingsWindow: View {
    @ObservedObject var store: StatusStore
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        SettingsView(store: store) { request in
            store.requestSetup(request)
            NSApp.activate(ignoringOtherApps: true)
            openWindow(id: "setup")
        }
        .task { await store.refresh() }
    }
}

/// Opens the setup window; closes the menu panel's actions over `openWindow`.
struct MenuHost: View {
    @ObservedObject var store: StatusStore
    let actions: MenuActions
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        if #available(macOS 14.0, *) {
            SettingsOpeningMenu(store: store, actions: windowActions)
        } else {
            // macOS 13 has no `openSettings`; this is the action the app menu's Settings item sends.
            MenuView(store: store, actions: withSettings(windowActions) {
                NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)
            })
        }
    }

    private func withSettings(_ actions: MenuActions, _ open: @escaping () -> Void) -> MenuActions {
        var a = actions
        a.openSettings = {
            NSApp.activate(ignoringOtherApps: true)
            open()
        }
        return a
    }

    private var windowActions: MenuActions {
        var a = actions
        a.openSetup = {
            NSApp.activate(ignoringOtherApps: true)
            openWindow(id: "setup")
        }
        a.restoreFile = {
            NSApp.activate(ignoringOtherApps: true)
            openWindow(id: "restore")
        }
        return a
    }
}

@available(macOS 14.0, *)
private struct SettingsOpeningMenu: View {
    @ObservedObject var store: StatusStore
    let actions: MenuActions
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        var a = actions
        a.openSettings = {
            NSApp.activate(ignoringOtherApps: true)
            openSettings()
        }
        return MenuView(store: store, actions: a)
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

/// The menu bar icon. Its `.task` runs at launch: with no backup yet, open the setup window.
struct MenuBarLabel: View {
    @ObservedObject var store: StatusStore
    @Environment(\.openWindow) private var openWindow
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var isBackingUp: Bool { if case .backingUp = store.overall { return true } else { return false } }

    var body: some View {
        // A plain SF Symbol is rendered as a template image: the system tints it for light/dark
        // menu bars and wallpapers. Each state has its own shape, so status never relies on colour.
        Image(systemName: store.overall.symbolName)
            .glazeActivityPulse(isBackingUp, reduceMotion: reduceMotion)
            .accessibilityLabel(store.overall.accessibilityLabel)
            .task {
                await store.refresh()
                // Nothing set up, or setup was interrupted: open the setup window.
                var open = store.overall == .notSetUp
                if case .needsSetupFinish = store.overall { open = true }
                if open {
                    NSApp.activate(ignoringOtherApps: true)
                    openWindow(id: "setup")
                }
            }
    }
}

struct SetupWindow: View {
    @ObservedObject var store: StatusStore
    @StateObject private var setup: SetupCoordinator
    @Environment(\.dismiss) private var dismiss
    @State private var show = false
    @State private var closeGuard = CloseGuard()

    init(store: StatusStore) {
        self.store = store
        _setup = StateObject(wrappedValue: SetupCoordinator.live(store: store))
    }

    var body: some View {
        SetupView(setup: setup, onClose: { dismiss() })
            .onDisappear {
                setup.reset()
                store.setSetupVisible(false)
            }
            .background(WindowReveal(show: $show))
            .background(WindowCloseGuard(guard: closeGuard))
            .task {
                closeGuard.configure(store: store, setup: setup)
                // SwiftUI opens this window at launch. It stays invisible until we know whether
                // there is anything to do; if not, it closes without ever showing.
                await store.refresh()
                let hadRequest = store.setupRequest != nil
                let resumed = applyResume()
                if store.overall == .notSetUp || resumed || hadRequest || setup.step != .destination {
                    show = true
                } else {
                    dismiss()
                }
            }
            // The menu asked for something while this window is already open.
            .onChange(of: store.setupRequest) { request in
                guard request != nil else { return }
                applyResume()
                show = true
            }
            .onChange(of: show) { visible in store.setSetupVisible(visible) }
    }

    /// Resume an unconfirmed key, a half-finished setup, or what the menu asked for.
    @discardableResult
    private func applyResume() -> Bool {
        let request = store.setupRequest
        store.clearSetupRequest()
        return setup.resume(report: store.report, request: request, pending: store.pendingRecoveryKey)
    }
}

/// Decides whether the setup window may close. A recovery key nobody confirmed saving is the one
/// thing that can't be recovered later, so closing then asks first.
@MainActor final class CloseGuard {
    private weak var store: StatusStore?
    private weak var setup: SetupCoordinator?
    func configure(store: StatusStore, setup: SetupCoordinator) { self.store = store; self.setup = setup }

    func mayClose() -> Bool {
        guard let store, store.pendingRecoveryKey != nil else { return true }
        if RecoveryKeyPrompt.userWantsToSeeKeyAgain() {
            setup?.showRecoveryKey()
            return false
        }
        return true // the key stays in memory: Show Recovery Key… in the menu
    }
}

/// Intercepts the window's close (red button, ⌘W) without taking over its delegate: the original
/// delegate keeps receiving everything.
struct WindowCloseGuard: NSViewRepresentable {
    let `guard`: CloseGuard

    func makeNSView(context: Context) -> NSView {
        let v = Probe()
        v.guardObject = self.guard
        return v
    }
    func updateNSView(_ v: NSView, context: Context) {}

    final class Probe: NSView {
        var guardObject: CloseGuard?
        private var proxy: Proxy?
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window, proxy == nil, let guardObject else { return }
            let p = Proxy(original: window.delegate, guard: guardObject)
            proxy = p
            window.delegate = p
        }
    }

    final class Proxy: NSObject, NSWindowDelegate {
        weak var original: NSWindowDelegate?
        let closeGuard: CloseGuard
        init(original: NSWindowDelegate?, guard g: CloseGuard) { self.original = original; closeGuard = g }

        func windowShouldClose(_ sender: NSWindow) -> Bool {
            let allowed = MainActor.assumeIsolated { closeGuard.mayClose() }
            return allowed && (original?.windowShouldClose?(sender) ?? true)
        }
        override func responds(to aSelector: Selector!) -> Bool {
            super.responds(to: aSelector) || (original?.responds(to: aSelector) ?? false)
        }
        override func forwardingTarget(for aSelector: Selector!) -> Any? {
            if let original, original.responds(to: aSelector) { return original }
            return super.forwardingTarget(for: aSelector)
        }
    }
}

/// Keeps the hosting window transparent (and click-through) until `show` turns true.
struct WindowReveal: NSViewRepresentable {
    @Binding var show: Bool
    func makeNSView(context: Context) -> NSView {
        let v = NSView()
        DispatchQueue.main.async { if !show { v.window?.alphaValue = 0; v.window?.ignoresMouseEvents = true } }
        return v
    }
    func updateNSView(_ v: NSView, context: Context) {
        DispatchQueue.main.async {
            v.window?.alphaValue = show ? 1 : 0
            v.window?.ignoresMouseEvents = !show
            if show { NSApp.activate(ignoringOtherApps: true); v.window?.makeKeyAndOrderFront(nil) }
        }
    }
}
