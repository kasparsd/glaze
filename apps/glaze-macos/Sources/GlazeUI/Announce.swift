import AppKit
import SwiftUI

/// Speaks `text` to VoiceOver without moving focus (HIG: Accessibility, VoiceOver). For results
/// and errors that appear as plain text after an action, which VoiceOver would not read on its own.
@MainActor
func announceToVoiceOver(_ text: String) {
    guard !text.isEmpty else { return }
    if #available(macOS 14, *) {
        AccessibilityNotification.Announcement(text).post()
    } else {
        NSAccessibility.post(
            element: NSApp.mainWindow ?? NSApp as Any,
            notification: .announcementRequested,
            userInfo: [
                .announcement: text,
                .priority: NSAccessibilityPriorityLevel.high.rawValue,
            ])
    }
}
