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
            MenuView(store: store, actions: actions)
        } label: {
            Image(systemName: store.overall.symbolName)
                .accessibilityLabel(store.overall.accessibilityLabel)
        }
        .menuBarExtraStyle(.window)
    }
}
