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
                       ["--profile", "Mac", "signin", "--server", "production", "--email", "a@b.co", "--json"])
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
        XCTAssertEqual(c.choice, .backblaze, "Backblaze is the default")
        XCTAssertEqual(c.serverArgument, "production")
        c.email = "me@example.com"
        XCTAssertFalse(c.canSignIn, "no password yet")
        c.password = "secret"
        XCTAssertTrue(c.canSignIn)
        c.choice = .glazeServer
        XCTAssertNil(c.serverArgument)
        XCTAssertFalse(c.canSignIn, "no server address yet")
        c.serverURL = "https://backup.example.com"
        XCTAssertEqual(c.serverArgument, "https://backup.example.com")
        XCTAssertTrue(c.canSignIn)
        XCTAssertEqual(c.folders, ["/h"])
    }

    func testBackblazeChoiceWording() {
        // Taking over (quit the Backblaze app, Glaze uploads) is the usual path; a new backup beside it is the other.
        XCTAssertEqual(Strings.backblazeChoiceDetail, "Upload to your Backblaze Personal Backup account.")
        XCTAssertTrue(Strings.backblazeBesideDetail.contains("choose Take over"))
        XCTAssertTrue(Strings.takeoverDoneDetail.contains("uploads this backup now"))
        XCTAssertEqual(Strings.setupDoneDetailBackblaze, "Glaze uploads these folders to your Backblaze account.")
        XCTAssertFalse(Strings.backgroundHint.contains("Backblaze"))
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
              echo '{"event":"error","message":"credential problem: {\"type\":\"bad_password\"}","retryable":true}'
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
          *"sources set"*)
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
        c.intent = .backup
        c.continueFromWelcome()
        c.choice = .glazeServer
        c.serverURL = "https://backup.example.com"
        c.email = "me@example.com"
        c.password = "wrong"
        c.signIn()
        XCTAssertTrue(c.isBusy)
        try await waitUntil("retryable error") { c.errorMessage != nil && !c.isBusy }
        XCTAssertEqual(c.step, .signIn, "error keeps the user on the page")
        XCTAssertTrue(c.errorMessage?.contains("password didn't work") == true)
        XCTAssertEqual(c.password, "", "a wrong password is cleared")

        // The same sign-in takes the corrected password.
        try await Task.sleep(nanoseconds: 200_000_000)
        c.password = "secret"; c.signIn()
        XCTAssertNil(c.errorMessage)
        try await waitUntil("totp challenge") { c.step == .code("totp") }
        var held: [PendingRecoveryKey] = []
        var confirmed = 0
        c.onRecoveryKeyHeld = { held.append($0) }
        c.onRecoveryKeyConfirmed = { confirmed += 1 }
        c.answer = "123456"; c.submitAnswer()
        // B2: the key is shown right after registration, before the folders.
        try await waitUntil("recovery key") { c.step == .recoveryKey }
        XCTAssertEqual(c.recoveryKey, "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567")
        XCTAssertEqual(held, [PendingRecoveryKey(key: "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567", backup: "Test-Mac", origin: .setup)])
        XCTAssertTrue(c.hasUnsavedRecoveryKey)

        // Gate: no progress until the user confirms.
        XCTAssertFalse(c.continueFromRecoveryKey())
        XCTAssertEqual(c.step, .recoveryKey)
        XCTAssertEqual(confirmed, 0)
        c.recoveryConfirmed = true
        XCTAssertTrue(c.continueFromRecoveryKey())
        XCTAssertEqual(confirmed, 1)
        XCTAssertEqual(c.step, .folders)
        XCTAssertNil(c.recoveryKey, "the key is dropped once confirmed")
        XCTAssertTrue(c.recoveryKeySaved)
        XCTAssertEqual(c.folders, ["/tmp/h"])
        XCTAssertEqual(c.password, "", "the password isn't kept after registration")
        XCTAssertNil(c.finishTask)

        c.addFolders(["/tmp/My Docs", "/tmp/h"])
        XCTAssertEqual(c.folders, ["/tmp/h", "/tmp/My Docs"])
        c.continueFromFolders()
        await c.accessTask?.value
        XCTAssertEqual(c.step, .finishing)
        await c.finishTask?.value
        XCTAssertEqual(c.step, .done)
        XCTAssertNil(c.errorMessage)
        XCTAssertNil(c.recoveryKey)
        XCTAssertFalse(c.isBackblaze)
        XCTAssertEqual(c.savedFolders, ["/tmp/h", "/tmp/My Docs"])
        XCTAssertEqual(c.serverDisplayName, "backup.example.com")

        let lines = try logLines()
        XCTAssertEqual(lines.filter { $0.contains("signin") }.count, 1, "one sign-in for both passwords")
        XCTAssertEqual(lines.first, "--profile Test-Mac signin --server https://backup.example.com --email me@example.com --json")
        XCTAssertTrue(lines.contains("stdin:wrong"))
        XCTAssertTrue(lines.contains("stdin:secret"))
        XCTAssertTrue(lines.contains("stdin:123456"))
        XCTAssertTrue(lines.contains("--profile Test-Mac sources set /tmp/h /tmp/My Docs"), "\(lines)")
        XCTAssertTrue(lines.contains("service install"))
        let dry = try XCTUnwrap(lines.firstIndex { $0.contains("sources set") })
        let svc = try XCTUnwrap(lines.firstIndex(of: "service install"))
        XCTAssertLessThan(dry, svc)
    }

    func testBackblazeRunUsesProductionAndSafetyWording() async throws {
        let c = SetupCoordinator(runner: try runner(["FAKE_DEST": "backblaze"]), backupName: "Test-Mac", homeFolder: "/tmp/h")
        c.intent = .backup
        c.continueFromWelcome()
        c.email = "me@example.com"
        c.password = "secret"; c.signIn()
        try await waitUntil("folders") { c.step == .folders }
        XCTAssertNil(c.recoveryKey, "Backblaze has no recovery key: registration goes straight to folders")
        c.continueFromFolders()
        await c.accessTask?.value
        XCTAssertEqual(c.step, .finishing)
        await c.finishTask?.value
        XCTAssertEqual(c.step, .done)
        XCTAssertTrue(c.isBackblaze)
        let lines = try logLines()
        XCTAssertEqual(lines.first, "--profile Test-Mac signin --server production --email me@example.com --json")
        XCTAssertTrue(lines.contains("service install"))
    }

    func testFatalSigninErrorKeepsTheDetails() async throws {
        let c = SetupCoordinator(runner: try runner(["FAKE_FATAL": "1"]), backupName: "Test-Mac", homeFolder: "/h")
        c.intent = .backup
        c.continueFromWelcome()
        c.choice = .glazeServer; c.serverURL = "https://x.example.com"; c.email = "me@example.com"; c.password = "secret"
        c.signIn()
        try await waitUntil("fatal error") { c.errorMessage != nil }
        XCTAssertEqual(c.errorMessage, "server unreachable")
        XCTAssertEqual(c.step, .signIn)
        XCTAssertEqual(c.password, "secret")
        XCTAssertFalse(c.isBusy)
    }

    func testFinishFailureStaysOnStepAndCanRetry() async throws {
        let c = SetupCoordinator(runner: try runner(["FAKE_DEST": "backblaze", "FAKE_FAIL": "1"]),
                                 backupName: "Test-Mac", homeFolder: "/tmp/h")
        c.intent = .backup
        c.continueFromWelcome()
        c.email = "me@example.com"; c.password = "secret"
        c.signIn()
        try await waitUntil("folders") { c.step == .folders }
        c.continueFromFolders()
        await c.accessTask?.value
        await c.finishTask?.value
        XCTAssertEqual(c.step, .finishing)
        XCTAssertEqual(c.errorMessage, "disk problem")
        XCTAssertFalse(try logLines().contains("service install"), "the service is not installed after a failed scan")
    }

    func testCancellingWhileTheCodeIsCheckedStillKeepsTheKey() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "Test-Mac", homeFolder: "/h")
        c.intent = .backup
        c.continueFromWelcome()
        var held: [PendingRecoveryKey] = []
        c.onRecoveryKeyHeld = { held.append($0) }
        c.choice = .glazeServer; c.serverURL = "https://x.example.com"; c.email = "me@example.com"; c.password = "secret"
        c.signIn()
        try await waitUntil("code") { c.step == .code("totp") }
        c.answer = "123456"; c.submitAnswer()
        c.reset() // Cancel, before `registered` arrives
        try await waitUntil("the key") { !held.isEmpty }
        XCTAssertEqual(held.first?.backup, "Test-Mac")
        XCTAssertEqual(c.step, .welcome)
    }

    func testOnlyANewBackupGoesPastTheWelcomeScreen() {
        let c = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h", hasBackblazeApp: false)
        XCTAssertEqual(c.step, .welcome)
        XCTAssertEqual(c.intent, .backup)
        XCTAssertEqual(c.intents, [.backup, .restore, .replace])
        for intent in [SetupCoordinator.Intent.restore, .replace] {
            c.intent = intent
            c.continueFromWelcome()
            XCTAssertEqual(c.step, .welcome)
            XCTAssertTrue(c.isShowingNotBuilt)
            c.isShowingNotBuilt = false
        }
        c.intent = .backup
        c.continueFromWelcome()
        XCTAssertEqual(c.step, .signIn)
        XCTAssertFalse(c.isShowingNotBuilt)
        c.back()
        XCTAssertEqual(c.step, .welcome)
    }

    func testTakeoverIsPreselectedBesideTheBackblazeApp() {
        let c = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h", hasBackblazeApp: true)
        XCTAssertEqual(c.intents, [.takeover, .backup, .restore, .replace])
        XCTAssertEqual(c.intent, .takeover)
        c.intent = .backup
        c.reset()
        XCTAssertEqual(c.intent, .takeover)
    }

    func testContinuingWithTakeoverOpensItsPageAndBackReturns() {
        let c = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h", hasBackblazeApp: true)
        c.continueFromWelcome()
        XCTAssertEqual(c.step, .takeover)
        XCTAssertFalse(c.isShowingNotBuilt)
        c.takeOver()
        XCTAssertEqual(c.step, .takeover, "nothing to take over before the check")
        c.back()
        XCTAssertEqual(c.step, .welcome)
    }

    func testRejectedCredentialsAreWorded() {
        XCTAssertEqual(Strings.friendlySigninError(#"credential problem: {"type":"bad_password"}"#), Strings.badPassword)
        XCTAssertEqual(Strings.friendlySigninError(#"credential problem: {"code":"bad_code","message":"incorrect code"}"#), Strings.badCode)
        XCTAssertEqual(Strings.friendlySigninError("server unreachable"), "server unreachable")
    }

    func testBackAndResendFromTheCodeStep() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "Test-Mac", homeFolder: "/h")
        c.intent = .backup
        c.continueFromWelcome()
        c.choice = .glazeServer; c.serverURL = "https://x.example.com"; c.email = "me@example.com"; c.password = "secret"
        c.signIn()
        try await waitUntil("code") { c.step == .code("totp") }
        c.resendCode()
        XCTAssertTrue(c.codeResent)
        try await waitUntil("code again") { c.step == .code("totp") && !c.isBusy }
        c.back()
        XCTAssertEqual(c.step, .signIn)
        XCTAssertFalse(c.isBusy)
        XCTAssertFalse(c.codeResent)
        XCTAssertEqual(c.password, "secret", "Back keeps what was typed")
        XCTAssertEqual(try logLines().filter { $0.contains("signin") }.count, 2, "resending signs in again")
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
          status) echo '{"v":1,"daemon":{"running":false,"state":"stopped"},"backups":[{"name":"a","registered":true,"sources":["/h"]}]}' ;;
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


@MainActor
final class SetupSafetyTests: XCTestCase {
    var dir: URL!
    var log: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-safety-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        log = dir.appendingPathComponent("argv.log")
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    func runner(_ body: String) throws -> BZClientRunner {
        let bin = dir.appendingPathComponent("bzclient")
        try "#!/bin/sh\necho \"$*\" >> \"$FAKE_LOG\"\n\(body)\n".write(to: bin, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.path)
        return BZClientRunner(binary: bin, environment: ["FAKE_LOG": log.path, "PATH": "/usr/bin:/bin"])
    }
    func lines() throws -> [String] { try String(contentsOf: log).split(separator: "\n").map(String.init) }

    func report(sources: [String], running: Bool = false, backup: String = "Mac", destination: String = "glaze") -> StatusReport {
        StatusReport(daemon: DaemonInfo(running: running, state: running ? "idle" : "stopped"),
                     backups: [BackupStatus(name: backup, server: "https://backup.example.com", destination: destination, sources: sources)])
    }
    let pending = PendingRecoveryKey(key: "AAAA-BBBB-CCCC-DDDD", backup: "Mac", origin: .setup)

    func testCloseKeepsTheKeyInTheStoreAndResumeShowsItAgain() {
        let store = StatusStore(report: report(sources: []))
        let c = SetupCoordinator.fixture(step: .recoveryKey, recoveryKey: pending.key)
        c.onRecoveryKeyHeld = { store.holdRecoveryKey($0) }
        store.holdRecoveryKey(pending) // what registration did
        XCTAssertTrue(c.hasUnsavedRecoveryKey)
        c.reset() // "Close Anyway"
        XCTAssertNil(c.recoveryKey, "the window forgets it...")
        XCTAssertEqual(store.pendingRecoveryKey, pending, "...the app doesn't")

        // Reopening (menu: Finish setting up / Show Recovery Key…) shows it before anything else.
        XCTAssertTrue(c.resume(report: store.report, request: .finishSetup(backup: "Mac"), pending: store.pendingRecoveryKey))
        XCTAssertEqual(c.step, .recoveryKey)
        XCTAssertEqual(c.recoveryKey, "AAAA-BBBB-CCCC-DDDD")
        XCTAssertEqual(c.purpose, .finishSetup(backup: "Mac"))
        c.onRecoveryKeyConfirmed = { store.confirmRecoveryKey() }
        c.recoveryConfirmed = true
        XCTAssertTrue(c.continueFromRecoveryKey())
        XCTAssertNil(store.pendingRecoveryKey, "confirmed: gone for good")
        XCTAssertEqual(c.step, .folders, "then on to the folders")
    }

    func testShowKeyAgainFromTheClosePrompt() {
        let c = SetupCoordinator.fixture(step: .folders, recoveryKey: "AAAA-BBBB")
        c.showRecoveryKey()
        XCTAssertEqual(c.step, .recoveryKey)
        let none = SetupCoordinator.fixture(step: .folders)
        none.showRecoveryKey()
        XCTAssertEqual(none.step, .folders, "no key waiting: nothing to show")
    }

    func testResumeHalfFinishedSetupOpensFolders() {
        let c = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h")
        XCTAssertTrue(c.resume(report: report(sources: []), request: nil, pending: nil))
        XCTAssertEqual(c.step, .folders)
        XCTAssertEqual(c.purpose, .finishSetup(backup: "Mac"))
        XCTAssertEqual(c.folders, [NSHomeDirectory()])
        XCTAssertEqual(c.serverDisplayName, "backup.example.com")
        // nothing to resume when set up
        let ok = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h")
        XCTAssertFalse(ok.resume(report: report(sources: ["/h"], running: true), request: nil, pending: nil))
        XCTAssertEqual(ok.step, .welcome)
        XCTAssertFalse(ok.resume(report: report(sources: ["/h"], running: true), request: .start, pending: nil))
        // never interrupts a sign-in in progress
        let mid = SetupCoordinator.fixture(step: .code("totp"))
        XCTAssertTrue(mid.resume(report: report(sources: []), request: nil, pending: nil))
        XCTAssertEqual(mid.step, .code("totp"))
    }

    func testFinishSetupRecordsFoldersThenStartsTheService() async throws {
        let c = SetupCoordinator(runner: try runner(""), backupName: "x", homeFolder: "/h")
        c.resume(report: report(sources: []), request: .finishSetup(backup: "Mac"), pending: nil)
        XCTAssertEqual(c.step, .folders)
        c.addFolders(["/tmp/Photos"])
        c.continueFromFolders()
        await c.accessTask?.value
        await c.finishTask?.value
        XCTAssertEqual(c.step, .done)
        XCTAssertEqual(try lines(), ["access --json", "--profile Mac sources set \(NSHomeDirectory()) /tmp/Photos", "service install"])
    }

    static let newKeyJSON = #"echo '{"v":1,"recovery_key":"ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567","retired_keys":1,"catalog_published":true,"warning":null,"future":1}'"#

    func testNewRecoveryKeyWarnsThenRunsRecoverySetupJsonAndHoldsTheKey() async throws {
        let c = SetupCoordinator(runner: try runner(SetupSafetyTests.newKeyJSON), backupName: "x", homeFolder: "/h")
        var held: [PendingRecoveryKey] = []
        c.onRecoveryKeyHeld = { held.append($0) }
        c.resume(report: report(sources: ["/h"], running: true), request: .newRecoveryKey(backup: "Mac"), pending: nil)
        XCTAssertEqual(c.step, .newKeyIntro, "warn first: the old key stops working")
        XCTAssertTrue(Strings.newRecoveryKeyDetail.contains("will stop working"))
        XCTAssertFalse(FileManager.default.fileExists(atPath: log.path), "nothing ran yet")
        c.createNewRecoveryKey()
        XCTAssertTrue(c.isBusy)
        await c.keyTask?.value
        XCTAssertEqual(try lines(), ["--profile Mac recovery setup --json"])
        XCTAssertEqual(c.step, .recoveryKey)
        XCTAssertEqual(c.recoveryKey, "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567")
        XCTAssertNil(c.recoveryWarning)
        XCTAssertEqual(held.first?.origin, .rotation)
        // same confirm flow, then done (not folders)
        XCTAssertFalse(c.continueFromRecoveryKey())
        c.recoveryConfirmed = true
        XCTAssertTrue(c.continueFromRecoveryKey())
        XCTAssertEqual(c.step, .done)
    }

    func testNewRecoveryKeySurfacesTheEnginesWarning() async throws {
        let json = #"echo '{"v":1,"recovery_key":"AAAA-BBBB-CCCC-DDDD","retired_keys":0,"catalog_published":false,"warning":"The server could not be reached; the catalog will be republished on the next pass."}'"#
        let c = SetupCoordinator(runner: try runner(json), backupName: "x", homeFolder: "/h")
        var held: [PendingRecoveryKey] = []
        c.onRecoveryKeyHeld = { held.append($0) }
        c.resume(report: report(sources: ["/h"], running: true), request: .newRecoveryKey(backup: "Mac"), pending: nil)
        c.createNewRecoveryKey()
        await c.keyTask?.value
        XCTAssertEqual(c.step, .recoveryKey, "the key is valid: show it")
        XCTAssertEqual(c.recoveryWarning, "The server could not be reached; the catalog will be republished on the next pass.")
        XCTAssertEqual(held.first?.warning, c.recoveryWarning, "the warning survives a closed window")
        // reopened from the menu: same key, same warning
        let again = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h")
        again.resume(report: report(sources: ["/h"], running: true), request: nil, pending: held.first)
        XCTAssertEqual(again.recoveryWarning, c.recoveryWarning)
    }

    func testNewRecoveryKeyFailureShowsBzclientsError() async throws {
        let c = SetupCoordinator(runner: try runner("echo 'server said no' >&2; exit 1"), backupName: "x", homeFolder: "/h")
        c.resume(report: report(sources: ["/h"], running: true), request: .newRecoveryKey(backup: "Mac"), pending: nil)
        c.createNewRecoveryKey()
        await c.keyTask?.value
        XCTAssertEqual(c.step, .newKeyIntro)
        XCTAssertEqual(c.errorMessage, "server said no")
        XCTAssertFalse(c.isBusy)
    }

    func testNewRecoveryKeyUnparsableOutputIsAnErrorThatLeaksNothing() async throws {
        let c = SetupCoordinator(runner: try runner("echo 'something unexpected'"), backupName: "x", homeFolder: "/h")
        c.resume(report: report(sources: ["/h"], running: true), request: .newRecoveryKey(backup: "Mac"), pending: nil)
        c.createNewRecoveryKey()
        await c.keyTask?.value
        XCTAssertNil(c.recoveryKey)
        XCTAssertTrue(c.errorMessage?.contains("couldn't read the new recovery key") == true)
        XCTAssertFalse(c.errorMessage?.contains("unexpected") == true)
    }

    func testRecoveryKeyJsonParser() {
        let ok = RecoveryKeyParser.parse(#"{"v":1,"recovery_key":"ABCD-EFGH","retired_keys":2,"catalog_published":true,"warning":null}"# + "\n")
        XCTAssertEqual(ok, NewRecoveryKey(key: "ABCD-EFGH", retiredKeys: 2, catalogPublished: true, warning: nil))
        // a log line before it, extra fields, CRLF
        let noisy = "note: something\r\n" + #"{"v":2,"recovery_key":"K-1","new_field":[1],"catalog_published":true}"# + "\r\n"
        XCTAssertEqual(RecoveryKeyParser.parse(noisy)?.key, "K-1")
        // a pending republish without words still warns
        let pending = RecoveryKeyParser.parse(#"{"recovery_key":"K-2","catalog_published":false,"warning":null}"#)
        XCTAssertEqual(pending?.catalogPublished, false)
        XCTAssertEqual(pending?.warning, Strings.catalogRepublishPending)
        // a blank warning is no warning
        XCTAssertNil(RecoveryKeyParser.parse(#"{"recovery_key":"K-3","warning":"  "}"#)?.warning)
        // not JSON, no key, empty: no key
        XCTAssertNil(RecoveryKeyParser.parse("ABCD-EFGH-IJKL-MNOP"))
        XCTAssertNil(RecoveryKeyParser.parse(#"{"recovery_key":""}"#))
        XCTAssertNil(RecoveryKeyParser.parse(#"{"error":"nope"}"#))
        XCTAssertNil(RecoveryKeyParser.parse(""))
    }

    func testBackblazeDoneSummary() {
        let c = SetupCoordinator.fixture(step: .done, choice: .backblaze, folders: ["/Users/me"])
        XCTAssertTrue(c.isBackblaze)
        XCTAssertEqual(c.serverDisplayName, "Backblaze")
        XCTAssertFalse(c.recoveryKeySaved)
    }
}


@MainActor
final class TakeoverTests: XCTestCase {
    var dir: URL!
    var log: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-takeover-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        log = dir.appendingPathComponent("argv.log")
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    /// A `bzclient` whose `inherit` check prints `check` and whose takeover runs `apply`.
    func coordinator(check: String, apply: String) throws -> SetupCoordinator {
        let bin = dir.appendingPathComponent("bzclient")
        try """
        #!/bin/sh
        echo "$*" >> "$FAKE_LOG"
        case "$*" in
          *--dry-run*) \(check) ;;
          *inherit*) \(apply) ;;
        esac
        """.write(to: bin, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.path)
        let runner = BZClientRunner(binary: bin, environment: ["FAKE_LOG": log.path, "PATH": "/usr/bin:/bin"])
        let c = SetupCoordinator(runner: runner, backupName: "Mac", homeFolder: "/h", hasBackblazeApp: true)
        c.continueFromWelcome()
        return c
    }
    func lines() throws -> [String] { try String(contentsOf: log).split(separator: "\n").map(String.init) }

    func report(live: Int) -> String {
        """
        echo '{"v":1,"kind":"inherit-dry-run","paths":{"live":\(live)},"disk":{"would_import":{"count":4,"bytes":4000},"would_upload":{"count":1,"bytes":10}}}'
        """
    }

    func testCheckThenTakeOverGoesOnToTheFolders() async throws {
        let c = try coordinator(check: report(live: 5), apply: "echo '{}'")
        var refreshed = false
        c.onFinished = { refreshed = true }
        c.checkTakeover()
        await c.takeoverTask?.value
        XCTAssertEqual(c.takeoverFindings, Takeover.Findings(inLog: 5, unchanged: 4, unchangedBytes: 4000, changed: 1, changedBytes: 10))
        XCTAssertEqual(c.step, .takeover, "the check changes nothing")
        c.takeOver()
        XCTAssertTrue(c.isTakingOver)
        c.back()
        c.reset()
        XCTAssertEqual(c.step, .takeover, "it can't be cancelled while it writes")
        await c.takeoverTask?.value
        XCTAssertEqual(c.step, .folders)
        XCTAssertTrue(c.tookOver)
        XCTAssertTrue(c.isBackblaze)
        XCTAssertEqual(c.backupInUse, "Mac")
        XCTAssertTrue(refreshed)
        XCTAssertEqual(try lines(), ["access --json", "--profile Mac inherit --dry-run --json", "--profile Mac inherit --json"])
    }

    func testARunningBackblazeAppIsSaidPlainlyAndCanBeRetried() async throws {
        let refusal = "echo 'inherit refused (1 reason(s)):\n  - the official Backblaze client is running (bzserv).' >&2; exit 2"
        let c = try coordinator(check: report(live: 5), apply: refusal)
        c.checkTakeover()
        await c.takeoverTask?.value
        c.takeOver()
        await c.takeoverTask?.value
        XCTAssertEqual(c.step, .takeover)
        XCTAssertEqual(c.takeoverProblem, Takeover.Problem(Strings.takeoverStillRunning))
        XCTAssertNotNil(c.takeoverFindings, "no need to check again")
        XCTAssertFalse(c.isBusy)
    }

    func testNoAccessOffersFullDiskAccess() async throws {
        let c = try coordinator(check: "echo 'error: /x/bzdatacenter: permission denied.' >&2; exit 1", apply: "exit 1")
        c.checkTakeover()
        await c.takeoverTask?.value
        XCTAssertEqual(c.takeoverProblem, Takeover.Problem(Strings.takeoverNoAccess, needsFullDiskAccess: true))
        XCTAssertNil(c.takeoverFindings)
    }

    func testAnEmptyBackupHasNothingToTakeOver() async throws {
        let c = try coordinator(check: report(live: 0), apply: "exit 1")
        c.checkTakeover()
        await c.takeoverTask?.value
        XCTAssertEqual(c.takeoverProblem?.message, Strings.takeoverNothingThere)
        XCTAssertNil(c.takeoverFindings)
    }

    func testAnUnknownRefusalIsShownAsTheEngineSaidIt() {
        XCTAssertEqual(Takeover.Problem.from("inherit refused (1 reason(s)):\n  - split log").message,
                       "inherit refused (1 reason(s)):\n  - split log")
        XCTAssertEqual(Takeover.Problem.from("error: /x: no such directory").message, Strings.takeoverNotFound)
    }
}


@MainActor
final class FullDiskAccessTests: XCTestCase {
    var dir: URL!
    var log: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-fda-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        log = dir.appendingPathComponent("argv.log")
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    /// `access --json` refuses Mail and Photos until the file `granted` exists in the test folder.
    func runner(dryRun: String = "exit 1") throws -> BZClientRunner {
        let bin = dir.appendingPathComponent("bzclient")
        let refused = #"{"v":1,"full_disk_access":false,"places":[{"id":"mail","name":"Mail","path":"/h/Library/Mail","readable":false},{"id":"safari","name":"Safari","path":"/h/Library/Safari/Bookmarks.plist","readable":null},{"id":"photos","name":"Photos library","path":"/h/Pictures/Photos Library.photoslibrary","readable":false}]}"#
        let granted = refused.replacingOccurrences(of: #""readable":false"#, with: #""readable":true"#)
            .replacingOccurrences(of: #""full_disk_access":false"#, with: #""full_disk_access":true"#)
        try """
        #!/bin/sh
        echo "$*" >> "$FAKE_LOG"
        case "$*" in
          "access --json") if [ -f "$FAKE_DIR/granted" ]; then echo '\(granted)'; else echo '\(refused)'; fi ;;
          "service restart") echo restarted ;;
          *--dry-run*) \(dryRun) ;;
        esac
        """.write(to: bin, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.path)
        return BZClientRunner(binary: bin, environment: ["FAKE_LOG": log.path, "FAKE_DIR": dir.path, "PATH": "/usr/bin:/bin"])
    }
    func lines() throws -> [String] { try String(contentsOf: log).split(separator: "\n").map(String.init) }
    func grant() throws { try "".write(to: dir.appendingPathComponent("granted"), atomically: true, encoding: .utf8) }

    func waitUntil(_ what: String, _ cond: @escaping () -> Bool) async throws {
        let end = Date().addingTimeInterval(10)
        while !cond() {
            if Date() > end { return XCTFail("timed out waiting for \(what)") }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
    }

    func testTheReport() throws {
        let r = try XCTUnwrap(FullDiskAccess.Report.parse(#"{"v":1,"full_disk_access":false,"places":[{"id":"mail","name":"Mail","path":"/h/Library/Mail","readable":false},{"id":"photos","name":"Photos library","path":"/h/Pictures/Photos Library.photoslibrary","readable":true}],"later":1}"#))
        XCTAssertFalse(r.isGranted)
        XCTAssertTrue(r.isPartial, "chosen folders on macOS 27.3")
        XCTAssertEqual(r.refused(within: ["/h"]).map(\.id), ["mail"])
        XCTAssertEqual(r.refused(within: ["/h/Library/"]).map(\.id), ["mail"])
        XCTAssertEqual(r.refused(within: ["/h/Documents", "/hx"]), [], "only places inside the chosen folders matter")
        XCTAssertTrue(FullDiskAccess.Report(fullDiskAccess: nil, places: []).isGranted, "an engine that can't say never blocks")
        XCTAssertNil(FullDiskAccess.Report.parse("full disk access: off"))
    }

    func testFoldersThatNeedAccessAskThenCarryOnWhenItArrives() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "x", homeFolder: "/h")
        c.accessPollInterval = 20_000_000
        c.resume(report: nil, request: .finishSetup(backup: "Mac"), pending: nil)
        c.removeFolder(NSHomeDirectory()); c.addFolders(["/h"])
        c.continueFromFolders()
        await c.accessTask?.value
        XCTAssertEqual(c.step, .fullDiskAccess)
        XCTAssertEqual(c.afterAccess, .finishing)
        XCTAssertEqual(c.accessPlaces.map(\.id), ["mail", "photos"], "places that aren't there aren't listed")
        XCTAssertFalse(c.accessGranted)
        c.didOpenPrivacySettings()
        try grant()
        try await waitUntil("the grant") { c.accessGranted && c.restartedService }
        XCTAssertTrue(try lines().contains("service restart"), "the daemon starts again with the new access")
        c.continueFromAccess()
        XCTAssertEqual(c.step, .finishing)
        await c.finishTask?.value
        XCTAssertEqual(c.step, .done)
    }

    func testFoldersOutsideProtectedPlacesDontAsk() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "x", homeFolder: "/h")
        c.resume(report: nil, request: .finishSetup(backup: "Mac"), pending: nil)
        c.removeFolder(NSHomeDirectory()); c.addFolders(["/h/Documents"])
        c.continueFromFolders()
        await c.accessTask?.value
        XCTAssertEqual(c.step, .finishing)
    }

    func testNotNowCarriesOnAndBackReturns() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "x", homeFolder: "/h")
        c.accessPollInterval = 20_000_000
        c.resume(report: nil, request: .finishSetup(backup: "Mac"), pending: nil)
        c.removeFolder(NSHomeDirectory()); c.addFolders(["/h"])
        c.continueFromFolders()
        await c.accessTask?.value
        c.back()
        XCTAssertEqual(c.step, .folders)
        c.continueFromFolders()
        await c.accessTask?.value
        XCTAssertEqual(c.step, .fullDiskAccess)
        c.continueFromAccess()
        XCTAssertEqual(c.step, .finishing, "Not Now never blocks the backup")
        XCTAssertFalse(try lines().contains("service restart"))
    }

    func testTakeoverAsksFirstThenChecks() async throws {
        let c = SetupCoordinator(runner: try runner(dryRun: "echo '{}'"), backupName: "Mac", homeFolder: "/h", hasBackblazeApp: true)
        c.accessPollInterval = 20_000_000
        c.continueFromWelcome()
        c.checkTakeover()
        await c.takeoverTask?.value
        XCTAssertEqual(c.step, .fullDiskAccess)
        XCTAssertEqual(c.afterAccess, .takeoverCheck)
        c.continueFromAccess()
        XCTAssertEqual(c.step, .takeover)
        await c.takeoverTask?.value
        XCTAssertTrue(try lines().contains("--profile Mac inherit --dry-run --json"), "the check runs after Not Now")
        XCTAssertEqual(try lines().filter { $0 == "access --json" }.count, 1, "and doesn't ask twice")
    }

    func testTheMenuOpensThePageOnItsOwn() async throws {
        let c = SetupCoordinator(runner: try runner(), backupName: "x", homeFolder: "/h")
        c.accessPollInterval = 20_000_000
        XCTAssertTrue(c.resume(report: nil, request: .fullDiskAccess, pending: nil))
        XCTAssertEqual(c.step, .fullDiskAccess)
        XCTAssertEqual(c.purpose, .fullDiskAccess)
        try await waitUntil("the first answer") { c.access != nil }
        c.back()
        XCTAssertEqual(c.step, .fullDiskAccess, "nothing to go back to")
        try grant()
        try await waitUntil("the grant") { c.accessGranted }
        c.continueFromAccess()
        XCTAssertEqual(c.step, .done)
    }

    func testStepsFollowTheMacsSystemSettings() {
        XCTAssertEqual(Strings.accessSteps(.classic).count, 3)
        XCTAssertTrue(Strings.accessSteps(.chooseOrBypass).joined().contains("Bypass System Protections"))
        XCTAssertTrue(Strings.fullDiskAccessHint(.chooseOrBypass).contains("Bypass System Protections"))
        XCTAssertFalse(Strings.fullDiskAccessHint(.classic).contains("bzclient"))
        XCTAssertEqual(Strings.list(["Mail"]), "Mail")
        XCTAssertEqual(Strings.list(["Mail", "Messages", "Photos library"]), "Mail, Messages and Photos library")
    }
}

final class FolderSelectionTests: XCTestCase {
    func testAFolderInsideAListedOneIsLeftOutAndExplained() {
        let r = FolderSelection.add(["/h/Documents"], to: ["/h"])
        XCTAssertEqual(r.folders, ["/h"])
        XCTAssertEqual(r.notes, [Strings.folderCovered("/h/Documents", by: "/h")])
    }

    func testAnOuterFolderReplacesTheOnesInsideIt() {
        let r = FolderSelection.add(["/h"], to: ["/h/a", "/h/b", "/other"])
        XCTAssertEqual(r.folders, ["/other", "/h"])
        XCTAssertEqual(r.notes.count, 2)
    }

    func testSimilarNamesAndOtherDrivesAreKept() {
        XCTAssertEqual(FolderSelection.add(["/h/ab"], to: ["/h/a"]).folders, ["/h/a", "/h/ab"])
        XCTAssertEqual(FolderSelection.add(["/Volumes/Photos"], to: ["/"]).folders, ["/", "/Volumes/Photos"])
    }

    func testASkippedFolderIsRefused() {
        let r = FolderSelection.add(["/private/tmp/x"], to: ["/h"], skipped: ["/private/tmp/x"])
        XCTAssertEqual(r.folders, ["/h"])
        XCTAssertEqual(r.notes, [Strings.folderSkipped("/private/tmp/x")])
    }
}
