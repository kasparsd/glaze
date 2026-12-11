import XCTest
@testable import GlazeCore

final class RunnerTests: XCTestCase {
    var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-test-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    @discardableResult
    func script(_ name: String, _ body: String, in d: URL? = nil) throws -> URL {
        let url = (d ?? dir).appendingPathComponent(name)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try "#!/bin/sh\n\(body)\n".write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
        return url
    }

    func testRunSuccessViaEnvOverride() async throws {
        let fake = try script("bzclient", "echo '\(documentedJSON.replacingOccurrences(of: "\n", with: " "))'\necho \"args: $@ data: $BZCLIENT_DATA\" >&2")
        let env = ["GLAZE_BZCLIENT": fake.path]
        let runner = try XCTUnwrap(BZClientRunner.discover(environment: env))
        XCTAssertEqual(runner.binary.path, fake.path)
        let r = try await runner.run(["status", "--all", "--json"])
        XCTAssertTrue(r.succeeded)
        XCTAssertEqual(r.exitCode, 0)
        XCTAssertEqual(try StatusReport.decode(Data(r.stdout.utf8)).backups.first?.pending, 45)
        XCTAssertTrue(r.stderr.contains("args: status --all --json"))
    }

    func testRunFailureCapturesStderrAndExitCode() async throws {
        let fake = try script("bzclient", "echo 'no such file' >&2\nexit 3")
        let r = try await BZClientRunner(binary: fake).run(["restore", "/x", "--to", "/y"])
        XCTAssertFalse(r.succeeded)
        XCTAssertEqual(r.exitCode, 3)
        XCTAssertEqual(r.failureMessage, "no such file")
        XCTAssertEqual(CommandResult(stdout: "", stderr: " ", exitCode: 2).failureMessage, "bzclient exited with code 2")
    }

    func testDataDirectoryIsPassedToChild() async throws {
        let fake = try script("bzclient", "echo \"$BZCLIENT_DATA\"")
        let r = try await BZClientRunner(binary: fake, dataDirectory: URL(fileURLWithPath: "/tmp/glaze-data")).run(["x"])
        XCTAssertEqual(r.stdout.trimmingCharacters(in: .whitespacesAndNewlines), "/tmp/glaze-data")
        XCTAssertEqual(BZClientRunner.defaultDataDirectory(environment: ["BZCLIENT_DATA": "/d"]).path, "/d")
        XCTAssertTrue(BZClientRunner.defaultDataDirectory(environment: [:]).path.hasSuffix("/.bzclient"))
    }

    func testLocateOrder() throws {
        let env = try script("env-bz", "true")
        let res = try script("Resources/bzclient", "true")
        let repo = dir.appendingPathComponent("repo")
        let rel = try script("target/release/bzclient", "true", in: repo)
        let dbg = try script("target/debug/bzclient", "true", in: repo)
        let fallback = try script("fallback/bzclient", "true")
        let deep = repo.appendingPathComponent("apps/glaze-macos/.build")
        try FileManager.default.createDirectory(at: deep, withIntermediateDirectories: true)

        func locate(_ e: [String: String], resources: URL?, roots: [URL]) -> String? {
            BZClientRunner.locate(environment: e, resourceURL: resources, searchRoots: roots,
                                  fallbackPaths: [fallback.path])?.standardizedFileURL.path
        }
        let resDir = res.deletingLastPathComponent()
        XCTAssertEqual(locate(["GLAZE_BZCLIENT": env.path], resources: resDir, roots: [deep]), env.standardizedFileURL.path)
        XCTAssertEqual(locate([:], resources: resDir, roots: [deep]), res.standardizedFileURL.path)
        XCTAssertEqual(locate([:], resources: nil, roots: [deep]), rel.standardizedFileURL.path)
        try FileManager.default.removeItem(at: rel)
        XCTAssertEqual(locate([:], resources: nil, roots: [deep]), dbg.standardizedFileURL.path)
        try FileManager.default.removeItem(at: dbg)
        XCTAssertEqual(locate([:], resources: nil, roots: [deep]), fallback.standardizedFileURL.path)
        XCTAssertNil(BZClientRunner.locate(environment: ["GLAZE_BZCLIENT": "/nonexistent"], resourceURL: nil,
                                           searchRoots: [], fallbackPaths: ["/nonexistent/bz"]))
    }

    @MainActor
    func testStoreRefreshAndActions() async throws {
        let log = dir.appendingPathComponent("calls.log")
        let json = documentedJSON.replacingOccurrences(of: "\n", with: " ")
        let fake = try script("bzclient", """
        echo "$@" >> '\(log.path)'
        case "$1" in
          status) echo '\(json)' ;;
          pause) echo 'nope' >&2; exit 1 ;;
          *) exit 0 ;;
        esac
        """)
        let store = StatusStore(runner: BZClientRunner(binary: fake), now: { Date(timeIntervalSince1970: 1765203900) })
        await store.refresh()
        XCTAssertEqual(store.overall, .backedUp(lastBackupAt: Date(timeIntervalSince1970: 1765203600)))
        XCTAssertTrue(store.canAct)

        await store.togglePause()
        XCTAssertEqual(store.message, StatusStore.Message(text: "nope", isError: true))
        await store.backUpNow()
        XCTAssertEqual(store.message?.isError, false)
        await store.restore(path: "/a b", to: "/c", backup: "Mum-s-MacBook")
        let calls = try String(contentsOf: log).split(separator: "\n").map(String.init)
        XCTAssertTrue(calls.contains("backup --all"))
        // B1: the backup is named; without --profile bzclient would use the `default` profile.
        XCTAssertTrue(calls.contains("--profile Mum-s-MacBook restore /a b --to /c"), "\(calls)")
        XCTAssertFalse(calls.contains { $0.hasPrefix("restore ") })
    }

    @MainActor
    func testStoreReportsBrokenBinary() async throws {
        let bad = try script("bzclient", "echo 'not json'")
        let store = StatusStore(runner: BZClientRunner(binary: bad))
        await store.refresh()
        XCTAssertEqual(store.overall, .needsAttention("Unexpected output from bzclient"))
        let none = StatusStore(runner: nil)
        guard case .needsAttention = none.overall else { return XCTFail() }
    }

    // MARK: Timeout and cancellation

    func testTimeoutTerminatesChild() async throws {
        let started = Date()
        do {
            _ = try await BZClientRunner(binary: URL(fileURLWithPath: "/bin/sleep")).run(["30"], timeout: 0.5)
            XCTFail("expected a timeout")
        } catch let e as RunnerError {
            XCTAssertEqual(e, .timedOut(seconds: 0.5))
            XCTAssertNotNil(e.errorDescription)
        }
        XCTAssertLessThan(Date().timeIntervalSince(started), 10)
    }

    func testCancellationTerminatesChild() async throws {
        let runner = BZClientRunner(binary: URL(fileURLWithPath: "/bin/sleep"))
        let started = Date()
        let task = Task { try await runner.run(["30"], timeout: nil) }
        try await Task.sleep(nanoseconds: 300_000_000)
        task.cancel()
        do {
            _ = try await task.value
            XCTFail("expected cancellation")
        } catch is CancellationError {}
        XCTAssertLessThan(Date().timeIntervalSince(started), 10)
    }

    func testCancelledBeforeStartNeverRuns() async throws {
        let marker = dir.appendingPathComponent("ran")
        let fake = try script("bzclient", "touch '\(marker.path)'")
        let runner = BZClientRunner(binary: fake)
        let task = Task {
            while !Task.isCancelled { try await Task.sleep(nanoseconds: 1_000_000) }
            return try await runner.run([], timeout: nil)
        }
        task.cancel()
        _ = try? await task.value
        XCTAssertFalse(FileManager.default.fileExists(atPath: marker.path))
    }

    func testFinishesBeforeTimeout() async throws {
        let fake = try script("bzclient", "echo ok")
        let r = try await BZClientRunner(binary: fake).run(["x"], timeout: 10)
        XCTAssertEqual(r.stdout.trimmingCharacters(in: .whitespacesAndNewlines), "ok")
    }

    func testSubcommandIgnoresBackupNameAndOptions() {
        XCTAssertEqual(BZClientRunner.subcommand(["--profile", "Mac", "restore", "/p"]), "restore")
        XCTAssertEqual(BZClientRunner.subcommand(["status", "--all"]), "status")
    }
}
