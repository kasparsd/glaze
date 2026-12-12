import XCTest
@testable import GlazeCore

@MainActor
final class UpdateControllerTests: XCTestCase {
    func testMirrorsTheBackend() {
        let backend = FixtureUpdaterBackend(automaticallyChecks: false)
        let c = UpdateController(backend: backend)
        XCTAssertTrue(c.isAvailable)
        XCTAssertFalse(c.automaticallyChecksForUpdates)
        c.setAutomaticallyChecks(true)
        XCTAssertTrue(backend.automaticallyChecksForUpdates)
        XCTAssertTrue(c.automaticallyChecksForUpdates)
        c.start()
        XCTAssertTrue(backend.started)
    }

    func testAFoundUpdateRenamesTheMenuItemUntilSeen() {
        let backend = FixtureUpdaterBackend()
        let c = UpdateController(backend: backend)
        XCTAssertEqual(c.menuItemTitle, "Check for Updates…")
        backend.availableUpdate = AvailableUpdate(version: "0.2.0")
        XCTAssertEqual(c.availableUpdate, AvailableUpdate(version: "0.2.0"))
        XCTAssertEqual(c.menuItemTitle, "Update Available…")
        c.checkForUpdates()
        XCTAssertEqual(backend.checks, 1)
        XCTAssertNil(c.availableUpdate)
        XCTAssertEqual(c.menuItemTitle, "Check for Updates…")
    }

    func testUnavailableBuildDoesNothing() {
        let c = UpdateController.unavailable()
        XCTAssertFalse(c.isAvailable)
        XCTAssertFalse(c.canCheckForUpdates)
        c.checkForUpdates()
        c.setAutomaticallyChecks(true)
        XCTAssertFalse(c.automaticallyChecksForUpdates)
    }

    func testLastChecked() {
        let now = Date(timeIntervalSince1970: 1_765_200_000)
        XCTAssertEqual(UpdateController(backend: FixtureUpdaterBackend()).lastCheckedText(now: now), "Never")
        let c = UpdateController(backend: FixtureUpdaterBackend(lastCheck: now.addingTimeInterval(-7200)))
        XCTAssertEqual(c.lastCheckedText(now: now), "2 hours ago")
    }
}

final class LaunchHistoryTests: XCTestCase {
    func testReportsOnlyTheFirstLaunchOfANewBuild() throws {
        let suite = "glaze-launch-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let h = LaunchHistory(defaults: defaults)
        XCTAssertNil(h.recordLaunch(build: "10"), "first launch ever is not an update")
        XCTAssertNil(h.recordLaunch(build: "10"), "relaunch of the same build")
        XCTAssertEqual(h.recordLaunch(build: "12"), "10")
        XCTAssertNil(h.recordLaunch(build: "12"))
    }

    func testNoBuildOutsideABundle() {
        // The test runner is not an .app.
        XCTAssertNil(LaunchHistory.currentBuild())
        XCTAssertEqual(AppVersion.display(), "Development build")
    }
}
