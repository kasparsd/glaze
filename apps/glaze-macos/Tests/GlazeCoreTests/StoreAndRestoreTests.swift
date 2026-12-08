import XCTest
@testable import GlazeCore

final class RestorePlannerTests: XCTestCase {
    var dir: URL!
    override func setUpWithError() throws {
        // /var/folders is a symlink to /private/var: exactly the canonicalization bzclient does.
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-restore-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("home/Photos"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("home/Docs"), withIntermediateDirectories: true)
        try "x".write(to: dir.appendingPathComponent("home/Docs/a.txt"), atomically: true, encoding: .utf8)
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    func b(_ name: String, _ sources: [String], dest: String = "glaze") -> BackupStatus {
        BackupStatus(name: name, destination: dest, sources: sources)
    }

    func testPicksTheBackupWhoseFoldersContainThePath() {
        let home = RestorePlanner.canonical(dir.appendingPathComponent("home").path)
        let plan = RestorePlanner.plan(path: dir.appendingPathComponent("home/Docs/a.txt").path,
                                       backups: [b("other", ["/nowhere"]), b("mine", [home])])
        XCTAssertEqual(plan, .backup("mine"))
    }

    func testMatchesThroughSymlinksAndForDeletedFiles() {
        // sources are canonical (as bzclient records them); the chosen path is not
        let canonicalHome = RestorePlanner.canonical(dir.appendingPathComponent("home").path)
        let viaSymlinkPath = dir.appendingPathComponent("home/Docs/../Docs/a.txt").path
        XCTAssertEqual(RestorePlanner.plan(path: viaSymlinkPath, backups: [b("mine", [canonicalHome])]), .backup("mine"))
        // a file that no longer exists still resolves through its existing parent
        let gone = dir.appendingPathComponent("home/Docs/deleted.txt").path
        XCTAssertEqual(RestorePlanner.plan(path: gone, backups: [b("mine", [canonicalHome])]), .backup("mine"))
        XCTAssertEqual(RestorePlanner.canonical(gone), canonicalHome + "/Docs/deleted.txt")
    }

    func testLongestPrefixWins() {
        let home = RestorePlanner.canonical(dir.appendingPathComponent("home").path)
        let photos = home + "/Photos"
        let plan = RestorePlanner.plan(path: photos + "/x.jpg", backups: [b("all", [home]), b("photos", [photos])])
        XCTAssertEqual(plan, .backup("photos"))
    }

    func testPrefixMatchRespectsPathComponents() {
        XCTAssertFalse(RestorePlanner.contains(root: "/Users/me/Doc", path: "/Users/me/Documents/a"))
        XCTAssertTrue(RestorePlanner.contains(root: "/Users/me/Doc", path: "/Users/me/Doc/a"))
        XCTAssertTrue(RestorePlanner.contains(root: "/", path: "/anything"))
        XCTAssertEqual(RestorePlanner.plan(path: "/Users/me/Documents/a", backups: [b("x", ["/Users/me/Doc"])]),
                       .ask(candidates: ["x"]))
    }

    func testAsksWhenNothingMatchesOrTwoMatchEqually() {
        XCTAssertEqual(RestorePlanner.plan(path: "/Elsewhere/a", backups: [b("a", ["/Users/me"]), b("b", ["/Volumes/x"])]),
                       .ask(candidates: ["a", "b"]))
        XCTAssertEqual(RestorePlanner.plan(path: "/Users/me/a", backups: [b("a", ["/Users/me"]), b("b", ["/Users/me"])]),
                       .ask(candidates: ["a", "b"]))
    }

    func testSkipsBackblazeAndUnregistered() {
        XCTAssertEqual(RestorePlanner.plan(path: "/Users/me/a", backups: [b("bb", ["/Users/me"], dest: "backblaze")]), .unavailable)
        XCTAssertEqual(RestorePlanner.plan(path: "/Users/me/a", backups: []), .unavailable)
        let gone = BackupStatus(name: "g", registered: false, sources: ["/Users/me"])
        XCTAssertEqual(RestorePlanner.plan(path: "/Users/me/a", backups: [gone]), .unavailable)
        XCTAssertEqual(RestorePlanner.plan(path: "/Users/me/a", backups: [b("bb", ["/Users/me"], dest: "backblaze"), b("g", ["/Users/me"])]),
                       .backup("g"))
    }
}

@MainActor
final class StoreBehaviourTests: XCTestCase {
    var dir: URL!
    var log: URL!
    override func setUpWithError() throws {
        Strings.displayLocale = Locale(identifier: "en_US")
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-store-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        log = dir.appendingPathComponent("argv.log")
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    func store(status: String, fail: String? = nil, interval: TimeInterval = 5, idle: TimeInterval = 60) throws -> StatusStore {
        let bin = dir.appendingPathComponent("bzclient")
        let failure = fail.map { "case \"$*\" in *\($0)*) echo 'boom: the server is unhappy' >&2; exit 1;; esac" } ?? ""
        try """
        #!/bin/sh
        echo "$*" >> "$FAKE_LOG"
        \(failure)
        case "$1" in status) echo '\(status)' ;; esac
        """.write(to: bin, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.path)
        return StatusStore(runner: BZClientRunner(binary: bin, environment: ["FAKE_LOG": log.path, "PATH": "/usr/bin:/bin"]),
                           pollInterval: interval, idlePollInterval: idle)
    }
    func calls() -> [String] { ((try? String(contentsOf: log)) ?? "").split(separator: "\n").map(String.init) }
    func statusCalls() -> Int { calls().filter { $0 == "status --all --json" }.count }

    func json(sources: String = "[\"/h\"]", dest: String = "glaze", v: Int = 1, running: Bool = true, extra: String = "") -> String {
        """
        {"v":\(v),"daemon":{"running":\(running),"state":"\(running ? "idle" : "stopped")"},"backups":[{"name":"Mac","registered":true,"destination":"\(dest)","sources":\(sources),"last_backup_at":1765203600\(extra)}]}
        """
    }

    func testRestoreErrorTextIsBzclientsOwn() async throws {
        let s = try store(status: json(), fail: "restore")
        let outcome = await s.restore(path: "/h/a", to: "/d/a", backup: "Mac")
        XCTAssertEqual(outcome, StatusStore.Message(text: "boom: the server is unhappy", isError: true))
        XCTAssertEqual(s.message, outcome)
        XCTAssertTrue(calls().contains("--backup Mac restore /h/a --to /d/a"))
    }

    func testBackUpNowSaysUploadForBackblaze() async throws {
        let bb = try store(status: json(dest: "backblaze"))
        await bb.refresh()
        await bb.backUpNow()
        XCTAssertEqual(bb.message, StatusStore.Message(text: "Upload finished", isError: false))
        try? FileManager.default.removeItem(at: log)
        let g = try store(status: json())
        await g.refresh()
        await g.backUpNow()
        XCTAssertEqual(g.message, StatusStore.Message(text: "Backup finished", isError: false))
    }

    func testStartServiceNeverStartsADaemonForABackupWithNoFolders() async throws {
        let s = try store(status: json(sources: "[]", running: false))
        await s.refresh()
        XCTAssertEqual(s.overall, .needsSetupFinish(backup: "Mac"))
        XCTAssertNotNil(s.incompleteBackup)
        await s.startService()
        XCTAssertFalse(calls().contains("service install"), "\(calls())")
        XCTAssertEqual(s.message?.isError, false)
        // with folders it does start
        let ok = try store(status: json(running: false))
        await ok.refresh()
        await ok.startService()
        XCTAssertTrue(calls().contains("service install"))
    }

    func testTakeOverRunsTheNamedBackupsTakeover() async throws {
        let s = try store(status: json())
        await s.takeOver(backup: "Mac")
        XCTAssertTrue(calls().contains("--backup Mac takeover"))
    }

    func testNewerContractShowsUpdateNoteButKeepsWorking() async throws {
        let s = try store(status: json(v: 2, extra: ",\"shiny_new_field\":{\"x\":1}"))
        await s.refresh()
        XCTAssertTrue(s.updateNeeded)
        XCTAssertEqual(s.overall, .backedUp(lastBackupAt: Date(timeIntervalSince1970: 1765203600)), "known fields still work")
        let old = try store(status: json())
        await old.refresh()
        XCTAssertFalse(old.updateNeeded)
        XCTAssertTrue(StatusReport(v: nil).isNewerThanSupported == false)
        XCTAssertTrue(Strings.updateGlazeNote.contains("Update Glaze"))
    }

    func testPollIntervalDependsOnVisibility() throws {
        let s = try store(status: json())
        XCTAssertEqual(s.currentPollInterval, 60, "hidden: slow")
        s.setMenuVisible(true)
        XCTAssertEqual(s.currentPollInterval, 5)
        s.setSetupVisible(true)
        s.setMenuVisible(false)
        XCTAssertEqual(s.currentPollInterval, 5, "the setup window alone keeps it fast")
        s.setSetupVisible(false)
        XCTAssertEqual(s.currentPollInterval, 60)
    }

    func testOpeningTheMenuRefreshesImmediatelyAndHiddenPollingIsSlow() async throws {
        let s = try store(status: json(), interval: 0.05, idle: 30)
        s.start()
        try await Task.sleep(nanoseconds: 300_000_000)
        XCTAssertEqual(statusCalls(), 1, "idle: one launch refresh, then the 30 s wait")
        s.setMenuVisible(true)
        try await Task.sleep(nanoseconds: 300_000_000)
        let whileOpen = statusCalls()
        XCTAssertGreaterThanOrEqual(whileOpen, 3, "immediately on open, then every 50 ms")
        s.setMenuVisible(false)
        try await Task.sleep(nanoseconds: 100_000_000)
        let afterClose = statusCalls()
        try await Task.sleep(nanoseconds: 300_000_000)
        XCTAssertEqual(statusCalls(), afterClose, "closed: back to the slow cadence")
        s.stop()
    }

    func testPendingRecoveryKeyLivesUntilConfirmed() throws {
        let s = try store(status: json())
        XCTAssertNil(s.pendingRecoveryKey)
        s.holdRecoveryKey(PendingRecoveryKey(key: "AAAA-BBBB", backup: "Mac", origin: .setup))
        XCTAssertNotNil(s.pendingRecoveryKey)
        s.confirmRecoveryKey()
        XCTAssertNil(s.pendingRecoveryKey)
        // no file named for the key anywhere in the data dir used by this store
        let files = (try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []
        XCTAssertFalse(files.contains { $0.lowercased().contains("key") })
    }

    func testHealthProblemUnreadableCount() {
        XCTAssertEqual(HealthProblem(condition: "unreadable", detail: "1,204 files can't be read").text, "1,204 files couldn't be read")
        XCTAssertEqual(HealthProblem(condition: "unreadable", detail: "1 file can't be read").text, "1 file couldn't be read")
        XCTAssertEqual(HealthProblem(condition: "unreadable", detail: "nope").text, "Some files couldn't be read")
    }
}
