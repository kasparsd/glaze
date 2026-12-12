import AppKit
import SwiftUI

/// Glaze lives in the menu bar and has no Dock icon (LSUIElement), but while one of its windows is
/// open it shows one, so the window can be found again with the Dock or Command-Tab. The icon goes
/// when the last window closes. HIG: The menu bar ("menu bar extras"), Windows.
@MainActor
enum DockPresence {
    private static var openWindows = 0

    static func windowAppeared() {
        openWindows += 1
        if openWindows == 1 {
            NSApplication.shared.setActivationPolicy(.regular)
            NSApplication.shared.activate(ignoringOtherApps: true)
        }
    }

    static func windowDisappeared() {
        openWindows = max(0, openWindows - 1)
        if openWindows == 0 { NSApplication.shared.setActivationPolicy(.accessory) }
    }
}

public extension View {
    /// Shows Glaze in the Dock while this window is open.
    func showsInDock() -> some View {
        onAppear { DockPresence.windowAppeared() }
            .onDisappear { DockPresence.windowDisappeared() }
    }
}
