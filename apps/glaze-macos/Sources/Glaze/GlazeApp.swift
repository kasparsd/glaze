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
    }
}

/// Opens the setup window; closes the menu panel's actions over `openWindow`.
struct MenuHost: View {
    @ObservedObject var store: StatusStore
    let actions: MenuActions
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        var a = actions
        a.openSetup = {
            NSApp.activate(ignoringOtherApps: true)
            openWindow(id: "setup")
        }
        return MenuView(store: store, actions: a)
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
                if store.overall == .notSetUp {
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

    init(store: StatusStore) {
        self.store = store
        _setup = StateObject(wrappedValue: SetupCoordinator.live(store: store))
    }

    var body: some View {
        SetupView(setup: setup, onClose: { dismiss() })
            .onDisappear { setup.reset() }
            .background(WindowReveal(show: $show))
            .task {
                // SwiftUI opens this window at launch. It stays invisible until we know whether
                // there is anything to set up; if not, it closes without ever showing.
                await store.refresh()
                if store.overall == .notSetUp || setup.step != .destination { show = true } else { dismiss() }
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
