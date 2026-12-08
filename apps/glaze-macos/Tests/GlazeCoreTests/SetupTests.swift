import XCTest
@testable import GlazeCore

final class SigninParsingTests: XCTestCase {
    func testChallengeShapes() {
        XCTAssertEqual(SigninEvent.parse(line: #"{"event":"challenge","type":"password"}"#), .challenge(type: "password"))
        XCTAssertEqual(SigninEvent.parse(line: #"{"event":"challenge","type":"totp"}"#), .challenge(type: "totp"))
        XCTAssertEqual(SigninEvent.parse(line: #"{"event":"challenge","type":"sms"}"#), .challenge(type: "sms"))
        XCTAssertEqual(SigninEvent.parse(line: #"{"event":"challenge","type":"email","extra":{"a":1}}"#), .challenge(type: "email"))
    }

    func testErrorShapes() {
        XCTAssertEqual(
            SigninEvent.parse(line: #"{"event":"error","message":"credential problem: bad_password","retryable":true}"#),
            .error(message: "credential problem: bad_password", retryable: true))
        XCTAssertEqual(SigninEvent.parse(line: #"{"event":"error","message":"server down","retryable":false}"#),
                       .error(message: "server down", retryable: false))
        // retryable missing means fatal
        XCTAssertEqual(SigninEvent.parse(line: #"{"event":"error","message":"x"}"#), .error(message: "x", retryable: false))
    }

    func testRegisteredWithAndWithoutKey() throws {
        let full = #"{"event":"registered","backup":"default","server":"https://backup.example.com","hguid":"h1","account_id":"a1","destination":"glaze","recovery":"ready","recovery_key":"ABCD-EFGH-IJKL","future_field":[1,2]}"#
        guard case .registered(let r)? = SigninEvent.parse(line: full) else { return XCTFail() }
        XCTAssertEqual(r, SigninRegistration(backup: "default", server: "https://backup.example.com", hguid: "h1",
                                             accountId: "a1", destination: "glaze", recovery: "ready",
                                             recoveryError: nil, recoveryKey: "ABCD-EFGH-IJKL"))
        let failed = #"{"event":"registered","destination":"glaze","recovery":"failed","recovery_error":"boom"}"#
        guard case .registered(let f)? = SigninEvent.parse(line: failed) else { return XCTFail() }
        XCTAssertEqual(f.recovery, "failed"); XCTAssertEqual(f.recoveryError, "boom"); XCTAssertNil(f.recoveryKey)
        let bb = #"{"event":"registered","destination":"backblaze","recovery":"unsupported"}"#
        guard case .registered(let b)? = SigninEvent.parse(line: bb) else { return XCTFail() }
        XCTAssertEqual(b.destination, "backblaze"); XCTAssertNil(b.recoveryKey)
    }

    func testIgnoresUnknownAndGarbage() {
        XCTAssertNil(SigninEvent.parse(line: #"{"event":"progress","pct":5}"#))
        XCTAssertNil(SigninEvent.parse(line: "Signing in…"))
        XCTAssertNil(SigninEvent.parse(line: ""))
        XCTAssertNil(SigninEvent.parse(line: "{not json"))
        XCTAssertNil(SigninEvent.parse(line: #"{"no":"event"}"#))
    }

    func testSessionArguments() {
        XCTAssertEqual(SigninSession.arguments(backup: "Mac", server: "production", email: "a@b.co"),
                       ["--backup", "Mac", "signin", "--server", "production", "--email", "a@b.co", "--json"])
        XCTAssertEqual(SigninSession.arguments(backup: nil, server: "https://x", email: "a@b.co").first, "signin")
    }
}

final class SetupHelpersTests: XCTestCase {
    func testServerURLValidation() {
        XCTAssertNotNil(SetupCoordinator.validateServerURL("https://backup.example.com"))
        XCTAssertNotNil(SetupCoordinator.validateServerURL("  http://192.168.1.5:8080  "))
        for bad in ["", "backup.example.com", "ftp://x.com", "https://", "https://a b.com", "javascript:alert(1)", "file:///etc"] {
            XCTAssertNil(SetupCoordinator.validateServerURL(bad), bad)
        }
    }

    func testEmailCheck() {
        XCTAssertTrue(SetupCoordinator.looksLikeEmail("me@example.com"))
        for bad in ["", "me", "me@", "@example.com", "me@example", "a b@example.com", "a@@b.com"] {
            XCTAssertFalse(SetupCoordinator.looksLikeEmail(bad), bad)
        }
    }

    func testBackupNameSanitizing() {
        XCTAssertEqual(SetupCoordinator.sanitizeBackupName("Mum's MacBook Pro"), "Mum-s-MacBook-Pro")
        XCTAssertEqual(SetupCoordinator.sanitizeBackupName("Ķīpsala’s iMac (2)"), "psala-s-iMac-2")
        XCTAssertEqual(SetupCoordinator.sanitizeBackupName("ok.name_1-x"), "ok.name_1-x")
        XCTAssertEqual(SetupCoordinator.sanitizeBackupName("--evil"), "evil")
        XCTAssertEqual(SetupCoordinator.sanitizeBackupName("日本語"), "my-mac")
        XCTAssertEqual(SetupCoordinator.defaultBackupName(computerName: nil), "my-mac")
        XCTAssertEqual(SetupCoordinator.defaultBackupName(computerName: "Anna’s Mac"), "Anna-s-Mac")
        let live = SetupCoordinator.defaultBackupName()
        XCTAssertNil(live.range(of: "[^A-Za-z0-9._-]", options: .regularExpression))
        XCTAssertFalse(live.isEmpty)
    }

    func testThousandsSeparatorAndPrompts() {
        let us = Locale(identifier: "en_US")
        XCTAssertEqual(Strings.plural(30345, "file", "files", locale: us), "30,345 files")
        XCTAssertEqual(Strings.plural(1, "file", "files", locale: us), "1 file")
        XCTAssertEqual(Strings.count(1234567, locale: Locale(identifier: "de_DE")), "1.234.567")
        XCTAssertEqual(Strings.challengePrompt("totp"), "Enter the 6-digit code from your authenticator app")
        XCTAssertEqual(Strings.challengePrompt("sms"), "We texted you a code")
        let real = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567"
        XCTAssertEqual(real.count, 39)
        let rows = Strings.recoveryKeyRows(real)
        XCTAssertEqual(rows.count, 2)
        XCTAssertEqual(rows.map(\.count), [4, 4])
        XCTAssertEqual(rows.flatMap { $0 }.joined(separator: "-"), real)
        XCTAssertEqual(Strings.recoveryKeyRows("AAAA-BBBB-CCCC-DDDD-EEEE-FFFF"), [["AAAA", "BBBB", "CCCC"], ["DDDD", "EEEE", "FFFF"]])
    }

    @MainActor
    func testDestinationChoiceMapsToServerArgument() {
        let c = SetupCoordinator(runner: nil, backupName: "m", homeFolder: "/h")
        XCTAssertNil(c.serverArgument)
        XCTAssertFalse(c.canContinueDestination)
        c.continueFromDestination()
        XCTAssertEqual(c.step, .destination)
        XCTAssertNotNil(c.errorMessage)
        c.serverURL = "https://backup.example.com"
        XCTAssertEqual(c.serverArgument, "https://backup.example.com")
        c.choice = .backblaze
        XCTAssertEqual(c.serverArgument, "production")
        XCTAssertTrue(c.canContinueDestination)
        XCTAssertEqual(c.folders, ["/h"])
    }

    func testBackblazeChoiceWording() {
        XCTAssertEqual(Strings.backblazeChoiceTitle, "Backblaze (experimental — runs alongside the Backblaze app)")
        let d = Strings.setupDoneDetail(backblaze: true)
        XCTAssertTrue(d.contains("runs alongside the Backblaze app"))
        for word in ["remove", "uninstall", "quit", "delete", "stop using"] {
            XCTAssertFalse(d.lowercased().contains(word), word)
        }
        XCTAssertFalse(Strings.setupDoneDetail(backblaze: false).contains("Backblaze"))
    }
}

@MainActor
final class SetupFlowTests: XCTestCase {
    var dir: URL!
    var log: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-setup-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        log = dir.appendingPathComponent("argv.log")
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    /// Fake bzclient: signin challenges for a password (wrong first, then right) and a totp code,
    /// then `registered`. Every invocation logs its argv and stdin answers.
    func fakeBinary() throws -> URL {
        let url = dir.appendingPathComponent("bzclient")
        let body = #"""
        #!/bin/sh
        echo "$*" >> "$FAKE_LOG"
        case "$*" in
          *signin*)
            if [ -n "$FAKE_FATAL" ]; then
              echo '{"event":"error","message":"server unreachable","retryable":false}'; exit 1
            fi
            echo '{"event":"challenge","type":"password"}'
            read -r pw; echo "stdin:$pw" >> "$FAKE_LOG"
            if [ "$pw" != "secret" ]; then
              echo '{"event":"error","message":"credential problem: bad_password","retryable":true}'
              echo '{"event":"challenge","type":"password"}'
              read -r pw; echo "stdin:$pw" >> "$FAKE_LOG"
            fi
            if [ "$FAKE_DEST" = "backblaze" ]; then
              echo '{"event":"registered","backup":"Test-Mac","server":"production","hguid":"h","account_id":"a","destination":"backblaze","recovery":"unsupported","future":1}'
              exit 0
            fi
            echo '{"event":"challenge","type":"totp"}'
            read -r code; echo "stdin:$code" >> "$FAKE_LOG"
            echo '{"event":"registered","backup":"Test-Mac","server":"https://backup.example.com","hguid":"h","account_id":"a","destination":"glaze","recovery":"ready","recovery_key":"ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567","future":{"x":1}}'
            ;;
          *dry-run*)
            if [ -n "$FAKE_FAIL" ]; then echo "disk problem" >&2; exit 1; fi
            ;;
        esac
        """#
        try body.write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
        return url
    }

    func runner(_ extra: [String: String] = [:]) throws -> BZClientRunner {
        var env = ["GLAZE_BZCLIENT": try fakeBinary().path, "FAKE_LOG": log.path,
                   "PATH": ProcessInfo.processInfo.environment["PATH"] ?? "/usr/bin:/bin"]
        env.merge(extra) { $1 }
        return try XCTUnwrap(BZClientRunner.discover(environment: env))
    }

    func waitUntil(_ what: String, timeout: TimeInterval = 10, _ cond: @escaping () -> Bool) async throws {
        let end = Date().addingTimeInterval(timeout)
        while !cond() {
            if Date() > end { return XCTFail("timed out waiting for \(what)") }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
    }

    func logLines() throws -> [String] {
        try String(contentsOf: log).split(separator: "\n").map(String.init)
    }

    func testFullGlazeRunWithRetryableError() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "Test-Mac", homeFolder: "/tmp/h")
        c.serverURL = "https://backup.example.com"
        c.email = "me@example.com"
        c.continueFromDestination()
        XCTAssertEqual(c.step, .email)
        c.submitEmail()
        XCTAssertTrue(c.isBusy)
        try await waitUntil("password challenge") { c.step == .challenge("password") }

        c.answer = "wrong"; c.submitAnswer()
        try await waitUntil("retryable error") { c.errorMessage != nil && !c.isBusy }
        XCTAssertEqual(c.step, .challenge("password"), "error keeps the user on the step")
        XCTAssertTrue(c.errorMessage?.contains("password didn't work") == true)

        c.answer = "secret"; c.submitAnswer()
        XCTAssertNil(c.errorMessage)
        try await waitUntil("totp challenge") { c.step == .challenge("totp") }
        c.answer = "123456"; c.submitAnswer()
        try await waitUntil("folders") { c.step == .folders }
        XCTAssertEqual(c.recoveryKey, "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567")
        XCTAssertEqual(c.folders, ["/tmp/h"])

        c.addFolders(["/tmp/My Docs", "/tmp/h"])
        XCTAssertEqual(c.folders, ["/tmp/h", "/tmp/My Docs"])
        c.continueFromFolders()
        XCTAssertEqual(c.step, .recoveryKey)

        // Gate: no progress until the user confirms.
        XCTAssertFalse(c.continueFromRecoveryKey())
        XCTAssertEqual(c.step, .recoveryKey)
        XCTAssertNil(c.finishTask)
        c.recoveryConfirmed = true
        XCTAssertTrue(c.continueFromRecoveryKey())
        XCTAssertEqual(c.step, .finishing)
        await c.finishTask?.value
        XCTAssertEqual(c.step, .done)
        XCTAssertNil(c.errorMessage)
        XCTAssertNil(c.recoveryKey, "the key is dropped once setup is done")
        XCTAssertFalse(c.isBackblaze)

        let lines = try logLines()
        XCTAssertEqual(lines.first, "--backup Test-Mac signin --server https://backup.example.com --email me@example.com --json")
        XCTAssertTrue(lines.contains("stdin:wrong"))
        XCTAssertTrue(lines.contains("stdin:secret"))
        XCTAssertTrue(lines.contains("stdin:123456"))
        XCTAssertTrue(lines.contains("--backup Test-Mac backup --dry-run /tmp/h /tmp/My Docs"), "\(lines)")
        XCTAssertTrue(lines.contains("service install"))
        let dry = try XCTUnwrap(lines.firstIndex { $0.contains("dry-run") })
        let svc = try XCTUnwrap(lines.firstIndex(of: "service install"))
        XCTAssertLessThan(dry, svc)
    }

    func testBackblazeRunUsesProductionAndSafetyWording() async throws {
        let c = SetupCoordinator(runner: try runner(["FAKE_DEST": "backblaze"]), backupName: "Test-Mac", homeFolder: "/tmp/h")
        c.choice = .backblaze
        c.email = "me@example.com"
        c.continueFromDestination()
        c.submitEmail()
        try await waitUntil("challenge") { c.step == .challenge("password") }
        c.answer = "secret"; c.submitAnswer()
        try await waitUntil("folders") { c.step == .folders }
        XCTAssertNil(c.recoveryKey)
        c.continueFromFolders() // no recovery key to show: straight to finishing
        XCTAssertEqual(c.step, .finishing)
        await c.finishTask?.value
        XCTAssertEqual(c.step, .done)
        XCTAssertTrue(c.isBackblaze)
        XCTAssertTrue(Strings.setupDoneDetail(backblaze: c.isBackblaze).contains("runs alongside the Backblaze app"))
        let lines = try logLines()
        XCTAssertEqual(lines.first, "--backup Test-Mac signin --server production --email me@example.com --json")
        XCTAssertTrue(lines.contains("service install"))
    }

    func testFatalSigninErrorReturnsToEmailStep() async throws {
        let c = SetupCoordinator(runner: try runner(["FAKE_FATAL": "1"]), backupName: "Test-Mac", homeFolder: "/h")
        c.serverURL = "https://x.example.com"; c.email = "me@example.com"
        c.continueFromDestination(); c.submitEmail()
        try await waitUntil("fatal error") { c.errorMessage != nil }
        XCTAssertEqual(c.errorMessage, "server unreachable")
        XCTAssertEqual(c.step, .email)
        XCTAssertFalse(c.isBusy)
    }

    func testFinishFailureStaysOnStepAndCanRetry() async throws {
        let c = SetupCoordinator(runner: try runner(["FAKE_DEST": "backblaze", "FAKE_FAIL": "1"]),
                                 backupName: "Test-Mac", homeFolder: "/tmp/h")
        c.choice = .backblaze; c.email = "me@example.com"
        c.continueFromDestination(); c.submitEmail()
        try await waitUntil("challenge") { c.step == .challenge("password") }
        c.answer = "secret"; c.submitAnswer()
        try await waitUntil("folders") { c.step == .folders }
        c.continueFromFolders()
        await c.finishTask?.value
        XCTAssertEqual(c.step, .finishing)
        XCTAssertEqual(c.errorMessage, "disk problem")
        XCTAssertFalse(try logLines().contains("service install"), "the service is not installed after a failed scan")
    }

    func testBackReturnsToEarlierSteps() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "Test-Mac", homeFolder: "/h")
        c.serverURL = "https://x.example.com"; c.email = "me@example.com"
        c.continueFromDestination(); c.back()
        XCTAssertEqual(c.step, .destination)
        c.continueFromDestination(); c.submitEmail()
        try await waitUntil("challenge") { c.step == .challenge("password") }
        c.back()
        XCTAssertEqual(c.step, .email)
        XCTAssertFalse(c.isBusy)
    }
}

@MainActor
final class StartServiceTests: XCTestCase {
    func testStartServiceRunsServiceInstallAndReportsFailure() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-svc-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let log = dir.appendingPathComponent("argv.log")
        let bin = dir.appendingPathComponent("bzclient")
        try """
        #!/bin/sh
        echo "$*" >> "$FAKE_LOG"
        case "$1" in
          status) echo '{"v":1,"daemon":{"running":false,"state":"stopped"},"backups":[{"name":"a","registered":true}]}' ;;
          service) if [ -n "$FAKE_FAIL" ]; then echo "launchctl said no" >&2; exit 1; fi ;;
        esac
        """.write(to: bin, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.path)
        let path = ProcessInfo.processInfo.environment["PATH"] ?? "/usr/bin:/bin"

        let ok = StatusStore(runner: BZClientRunner(binary: bin, environment: ["FAKE_LOG": log.path, "PATH": path]))
        await ok.refresh()
        XCTAssertEqual(ok.overall, .daemonStopped)
        XCTAssertEqual(OverallState.daemonStopped.detail(), "Backups are not running.")
        await ok.startService()
        XCTAssertEqual(ok.message, StatusStore.Message(text: "Backups started", isError: false))
        XCTAssertFalse(ok.isWorking)
        let lines = try String(contentsOf: log).split(separator: "\n").map(String.init)
        XCTAssertTrue(lines.contains("service install"), "\(lines)")
        XCTAssertEqual(lines.last, "status --all --json", "status is refreshed after the install")

        let bad = StatusStore(runner: BZClientRunner(binary: bin, environment: ["FAKE_LOG": log.path, "PATH": path, "FAKE_FAIL": "1"]))
        await bad.startService()
        XCTAssertEqual(bad.message, StatusStore.Message(text: "launchctl said no", isError: true))
    }
}
