import XCTest
@testable import GlazeCore

/// Stands in for SMAppService: records what the installer asks of it.
final class FakeLoginService: LoginServiceRegistering, @unchecked Sendable {
    private let lock = NSLock()
    private var _calls: [String] = []
    private var _status: LoginServiceStatus
    let isAvailable: Bool
    /// What `status` becomes after `register()`.
    let afterRegister: LoginServiceStatus
    let registerError: Error?

    init(available: Bool = true, status: LoginServiceStatus = .notRegistered,
         afterRegister: LoginServiceStatus = .enabled, registerError: Error? = nil) {
        isAvailable = available; _status = status
        self.afterRegister = afterRegister; self.registerError = registerError
    }

    var calls: [String] { lock.withLock { _calls } }
    var status: LoginServiceStatus { lock.withLock { _status } }
    private func record(_ c: String) { lock.withLock { _calls.append(c) } }

    func register() async throws {
        record("register")
        lock.withLock { _status = afterRegister }
        if let registerError { throw registerError }
    }
    func unregister() async throws {
        record("unregister")
        lock.withLock { _status = .notRegistered }
    }
    func openSettings() { record("openSettings") }
}

@MainActor
final class DaemonInstallerTests: XCTestCase {
    var dir: URL!
    var log: URL!
    var legacy: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-login-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        log = dir.appendingPathComponent("argv.log")
        legacy = dir.appendingPathComponent("net.glaze.bzclient.plist")
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    func runner(fail: Bool = false) throws -> BZClientRunner {
        let bin = dir.appendingPathComponent("bzclient")
        try """
        #!/bin/sh
        echo "$*" >> "$FAKE_LOG"
        if [ "$1" = service ] && [ -n "$FAKE_FAIL" ]; then echo "launchctl said no" >&2; exit 1; fi
        """.write(to: bin, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.path)
        return BZClientRunner(binary: bin, environment: ["FAKE_LOG": log.path, "PATH": "/usr/bin:/bin", "FAKE_FAIL": fail ? "1" : ""])
    }
    func lines() -> [String] {
        ((try? String(contentsOf: log)) ?? "").split(separator: "\n").map(String.init)
    }

    func testRegistersTheBundledAgentWithoutTouchingBzclient() async throws {
        let login = FakeLoginService()
        let out = try await DaemonInstaller(runner: runner(), login: login, legacyPlist: legacy).start()
        XCTAssertEqual(out, .started)
        XCTAssertEqual(login.calls, ["register"])
        XCTAssertEqual(lines(), [])
    }

    func testOlderInstallIsRemovedBeforeRegistering() async throws {
        try "old".write(to: legacy, atomically: true, encoding: .utf8)
        let login = FakeLoginService()
        let out = try await DaemonInstaller(runner: runner(), login: login, legacyPlist: legacy).start()
        XCTAssertEqual(out, .started)
        XCTAssertEqual(lines(), ["service uninstall"])
        XCTAssertEqual(login.calls, ["register"], "registered only after the uninstall ran")
    }

    func testFailedUninstallStopsBeforeRegistering() async throws {
        try "old".write(to: legacy, atomically: true, encoding: .utf8)
        let login = FakeLoginService()
        let out = try await DaemonInstaller(runner: runner(fail: true), login: login, legacyPlist: legacy).start()
        XCTAssertEqual(out, .failed("launchctl said no"))
        XCTAssertEqual(login.calls, [])
    }

    func testAlreadyEnabledAgentIsReloaded() async throws {
        let login = FakeLoginService(status: .enabled)
        let out = try await DaemonInstaller(runner: runner(), login: login, legacyPlist: legacy).start()
        XCTAssertEqual(out, .started)
        XCTAssertEqual(login.calls, ["unregister", "register"])
    }

    func testOutsideABundleFallsBackToServiceInstall() async throws {
        let login = FakeLoginService(available: false)
        let out = try await DaemonInstaller(runner: runner(), login: login, legacyPlist: legacy).start()
        XCTAssertEqual(out, .started)
        XCTAssertEqual(lines(), ["service install"])
        XCTAssertEqual(login.calls, [])

        let bad = try await DaemonInstaller(runner: runner(fail: true), login: login, legacyPlist: legacy).start()
        XCTAssertEqual(bad, .failed("launchctl said no"))
    }

    func testRegistrationFailureFallsBackToServiceInstall() async throws {
        struct Boom: Error {}
        let login = FakeLoginService(afterRegister: .notFound, registerError: Boom())
        let out = try await DaemonInstaller(runner: runner(), login: login, legacyPlist: legacy).start()
        guard case .startedWithoutRegistration = out else { return XCTFail("says macOS refused it, got \(out)") }
        XCTAssertEqual(lines(), ["service install"])
    }

    func testNeedsApprovalOpensSystemSettings() async throws {
        let login = FakeLoginService(afterRegister: .requiresApproval)
        let out = try await DaemonInstaller(runner: runner(), login: login, legacyPlist: legacy).start()
        XCTAssertEqual(out, .needsApproval)
        XCTAssertEqual(login.calls, ["register", "openSettings"])
        XCTAssertEqual(lines(), [])

        // A register that throws while approval is pending is the same answer.
        struct Denied: Error {}
        let throwing = FakeLoginService(afterRegister: .requiresApproval, registerError: Denied())
        let again = try await DaemonInstaller(runner: runner(), login: throwing, legacyPlist: legacy).start()
        XCTAssertEqual(again, .needsApproval)
        XCTAssertEqual(throwing.calls, ["register", "openSettings"])
    }

    func testStoreShowsTheApprovalMessage() async throws {
        let store = StatusStore(runner: try runner())
        store.loginService = FakeLoginService(afterRegister: .requiresApproval)
        store.legacyServicePlist = legacy
        await store.startService()
        XCTAssertEqual(store.message, StatusStore.Message(text: Strings.loginItemNeedsApproval, isError: false))
        XCTAssertFalse(store.message?.text.contains("bzclient") ?? true)
    }

    func testSetupFinishingReportsApprovalAndRegisters() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "Mac", homeFolder: "/h")
        let login = FakeLoginService(afterRegister: .requiresApproval)
        c.loginService = login
        c.legacyServicePlist = legacy
        await c.runFinish()
        XCTAssertEqual(c.errorMessage, Strings.loginItemNeedsApproval)
        XCTAssertNotEqual(c.step, .done)
        XCTAssertEqual(login.calls, ["register", "openSettings"])
        XCTAssertFalse(lines().contains("service install"))
    }
}

final class SMLoginServiceTests: XCTestCase {
    func testNotAvailableOutsideABundleWithThePlist() throws {
        XCTAssertFalse(SMLoginService(bundleURL: URL(fileURLWithPath: "/tmp/not-an-app")).isAvailable)
        let app = FileManager.default.temporaryDirectory.appendingPathComponent("T-\(UUID().uuidString).app")
        defer { try? FileManager.default.removeItem(at: app) }
        XCTAssertFalse(SMLoginService(bundleURL: app).isAvailable, "no plist inside")
        let dir = app.appendingPathComponent("Contents/Library/LaunchAgents")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "x".write(to: dir.appendingPathComponent("net.glaze.bzclient.plist"), atomically: true, encoding: .utf8)
        XCTAssertTrue(SMLoginService(bundleURL: app).isAvailable)
    }
}
