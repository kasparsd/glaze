import XCTest
@testable import GlazeCore

@MainActor
final class UpdateControllerTests: XCTestCase {
    let changelog = Changelog.parse("""
    ## 0.3.0 — 2027-01-10
    - **Fixed:** three
    ## 0.2.0 — 2026-12-20
    - **New:** two
    ## 0.1.0 — 2026-12-12
    - **New:** one
    """)
    let offer = UpdateOffer(version: "0.2.0", build: "420", notes: "- **New:** two\n- **Fixed:** a bug\n")

    func controller(_ backend: FixtureUpdaterBackend, version: String = "0.1.0", from: String? = nil) -> UpdateController {
        UpdateController(backend: backend, currentVersion: version, changelog: changelog, updatedFrom: from)
    }

    func testMirrorsTheBackendSettings() {
        let backend = FixtureUpdaterBackend(automaticallyChecks: false)
        let c = controller(backend)
        XCTAssertTrue(c.isAvailable)
        c.setAutomaticallyChecks(true)
        XCTAssertTrue(backend.automaticallyChecksForUpdates)
        XCTAssertTrue(c.automaticallyChecksForUpdates)
        c.start()
        XCTAssertTrue(backend.started)
    }

    func testAFoundUpdateIsNamedInTheMenuAndCarriesItsNotes() {
        let backend = FixtureUpdaterBackend()
        let c = controller(backend)
        XCTAssertEqual(c.menuItemTitle, "Check for Updates…")
        XCTAssertNil(c.menuNote)
        backend.phase = .available(offer)
        XCTAssertEqual(c.menuItemTitle, "Update Available…")
        XCTAssertEqual(c.menuNote, "Glaze 0.2.0 is available")
        XCTAssertEqual(c.phase.offer?.release?.bullets, ["**New:** two", "**Fixed:** a bug"])
        backend.phase = .readyToInstall(offer)
        XCTAssertEqual(c.menuItemTitle, "Install Update…")
        XCTAssertEqual(c.menuNote, "Glaze 0.2.0 installs when Glaze quits")
    }

    func testCriticalUpdatesSaySo() {
        var o = offer; o.isCritical = true
        let c = controller(FixtureUpdaterBackend(phase: .available(o)))
        XCTAssertEqual(c.menuNote, "Important update: Glaze 0.2.0")
    }

    func testChoicesGoToTheBackend() {
        let backend = FixtureUpdaterBackend(phase: .available(offer))
        let c = controller(backend)
        c.respond(.install)
        XCTAssertEqual(backend.choices, [.install])
        XCTAssertEqual(c.phase, .downloading(offer, progress: nil))
        c.checkForUpdates()
        XCTAssertEqual(backend.checks, 0, "no new check while downloading")
        c.respond(.cancel)
        XCTAssertEqual(c.phase, .idle)
        c.checkForUpdates()
        XCTAssertEqual(backend.checks, 1)
        XCTAssertEqual(c.phase, .checking)
    }

    func testFocusIsConsumedOnce() {
        let c = controller(FixtureUpdaterBackend())
        XCTAssertFalse(c.consumeFocus())
        c.requestFocus()
        XCTAssertEqual(c.focusRequests, 1)
        XCTAssertTrue(c.consumeFocus())
        XCTAssertFalse(c.consumeFocus())
    }

    func testWhatsNewAfterAnUpdateCoversEveryReleaseSinceTheOldVersion() {
        let c = controller(FixtureUpdaterBackend(), version: "0.3.0", from: "0.1.0")
        XCTAssertEqual(c.whatsNew.map(\.version), ["0.3.0", "0.2.0"])
        XCTAssertEqual(c.menuNote, "Glaze was updated to 0.3.0")
        c.acknowledgeWhatsNew()
        XCTAssertNil(c.menuNote)
        XCTAssertEqual(c.whatsNew, [], "once seen, the notes live in Release Notes… only")
        XCTAssertTrue(controller(FixtureUpdaterBackend(), version: "0.3.0").whatsNew.isEmpty, "no update, no news")
    }

    func testUnavailableBuildDoesNothing() {
        let c = UpdateController.unavailable()
        XCTAssertFalse(c.isAvailable)
        c.checkForUpdates()
        c.setAutomaticallyChecks(true)
        XCTAssertFalse(c.automaticallyChecksForUpdates)
        XCTAssertEqual(c.phase, .idle)
    }

    func testLastChecked() {
        let now = Date(timeIntervalSince1970: 1_765_200_000)
        XCTAssertEqual(controller(FixtureUpdaterBackend()).lastCheckedText(now: now), "Never")
        let c = controller(FixtureUpdaterBackend(lastCheck: now.addingTimeInterval(-7200)))
        XCTAssertEqual(c.lastCheckedText(now: now), "2 hours ago")
    }
}

final class LaunchHistoryTests: XCTestCase {
    func testReportsOnlyTheFirstLaunchOfANewBuild() throws {
        let suite = "glaze-launch-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let h = LaunchHistory(defaults: defaults)
        XCTAssertNil(h.recordLaunch(build: "10", version: "0.1.0"), "first launch ever is not an update")
        XCTAssertNil(h.recordLaunch(build: "10", version: "0.1.0"), "relaunch of the same build")
        XCTAssertEqual(h.recordLaunch(build: "12", version: "0.2.0"), LaunchHistory.Previous(build: "10", version: "0.1.0"))
        XCTAssertNil(h.recordLaunch(build: "12", version: "0.2.0"))
    }

    func testABuildThatRecordedNoVersion() throws {
        let suite = "glaze-launch-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set("9", forKey: LaunchHistory.buildKey)
        XCTAssertEqual(LaunchHistory(defaults: defaults).recordLaunch(build: "12", version: "0.2.0"),
                       LaunchHistory.Previous(build: "9", version: nil))
    }

    func testNoBuildOutsideABundle() {
        XCTAssertNil(LaunchHistory.currentBuild())
        XCTAssertNil(AppVersion.short())
        XCTAssertEqual(AppVersion.display(), "Development build")
    }
}

final class DaemonVersionTests: XCTestCase {
    func testMismatchNeedsBothVersionsAndARunningDaemon() throws {
        func report(_ json: String) throws -> StatusReport { try StatusReport.decode(Data(json.utf8)) }
        let differ = try report(#"{"v":1,"engine_version":"0.2.0+420","daemon":{"running":true,"state":"idle","version":"0.1.0+412"},"backups":[]}"#)
        XCTAssertEqual(differ.engineVersion, "0.2.0+420")
        XCTAssertEqual(differ.daemon?.version, "0.1.0+412")
        XCTAssertTrue(differ.daemonRunsOtherVersion)
        XCTAssertFalse(try report(#"{"v":1,"engine_version":"0.2.0+420","daemon":{"running":true,"state":"idle","version":"0.2.0+420"},"backups":[]}"#).daemonRunsOtherVersion)
        XCTAssertFalse(try report(#"{"v":1,"engine_version":"0.2.0+420","daemon":{"running":true,"state":"idle"},"backups":[]}"#).daemonRunsOtherVersion)
        XCTAssertFalse(try report(#"{"v":1,"engine_version":"0.2.0+420","daemon":{"running":false,"state":"stopped","version":"0.1.0"},"backups":[]}"#).daemonRunsOtherVersion)
    }
}
