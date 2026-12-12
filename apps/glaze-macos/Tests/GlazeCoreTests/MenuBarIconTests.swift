import AppKit
import XCTest
@testable import GlazeCore
@testable import GlazeUI

final class MenuBarIconTests: XCTestCase {
    func testEveryStateGetsTheMuffinWithItsBadge() {
        XCTAssertEqual(MenuBarIcon.badge(for: .backedUp(lastBackupAt: nil)), .none)
        XCTAssertEqual(MenuBarIcon.badge(for: .uploadedToBackblaze(lastUploadAt: nil)), .none)
        XCTAssertEqual(MenuBarIcon.badge(for: .backingUp(filesLeft: 3)), .busy)
        XCTAssertEqual(MenuBarIcon.badge(for: .firstBackup(filesLeft: 3)), .busy)
        XCTAssertEqual(MenuBarIcon.badge(for: .paused), .pause)
        XCTAssertEqual(MenuBarIcon.badge(for: .needsFullDiskAccess), .alert)
        XCTAssertEqual(MenuBarIcon.badge(for: .needsAttention("x")), .alert)
        XCTAssertEqual(MenuBarIcon.badge(for: .daemonStopped), .off)
        XCTAssertEqual(MenuBarIcon.badge(for: .notSetUp), .off)
    }

    func testItIsATemplateImageThatSaysTheState() {
        let image = MenuBarIcon.image(for: .paused)
        XCTAssertTrue(image.isTemplate, "the system tints it for the menu bar")
        XCTAssertEqual(image.size, NSSize(width: 18, height: 18))
        XCTAssertEqual(image.accessibilityDescription, OverallState.paused.accessibilityLabel)
    }

    func testTheLogoPathsParse() {
        let glaze = SVGPath.cgPath("M6 33C6 18 18 8 32 8S58 18 58 33Z")
        XCTAssertEqual(glaze.boundingBoxOfPath.minX, 6, accuracy: 0.01)
        XCTAssertEqual(glaze.boundingBoxOfPath.maxX, 58, accuracy: 0.01)
        let cup = SVGPath.cgPath("M12.5 35L16.8 50Q17.8 53.5 21.8 53.5H42.2Z")
        XCTAssertEqual(cup.boundingBoxOfPath.maxY, 53.5, accuracy: 0.01)
    }
}
