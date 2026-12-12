import XCTest
@testable import GlazeCore

final class CanonicalPathTests: XCTestCase {
    var dir: URL!
    override func setUpWithError() throws {
        // /var/folders is a symlink to /private/var: exactly the canonicalization bzclient does.
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-restore-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir.appendingPathComponent("home/Docs"), withIntermediateDirectories: true)
        try "x".write(to: dir.appendingPathComponent("home/Docs/a.txt"), atomically: true, encoding: .utf8)
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    func testResolvesSymlinksAndDeletedFiles() {
        let home = CanonicalPath.canonical(dir.appendingPathComponent("home").path)
        XCTAssertTrue(home.hasPrefix("/private/var") || !dir.path.hasPrefix("/var"), home)
        let gone = dir.appendingPathComponent("home/Docs/deleted.txt").path
        XCTAssertEqual(CanonicalPath.canonical(gone), home + "/Docs/deleted.txt")
        XCTAssertEqual(CanonicalPath.canonical(dir.appendingPathComponent("home/Docs/../Docs").path), home + "/Docs")
    }

    func testContainmentRespectsPathComponents() {
        XCTAssertFalse(CanonicalPath.contains(root: "/Users/me/Doc", path: "/Users/me/Documents/a"))
        XCTAssertTrue(CanonicalPath.contains(root: "/Users/me/Doc", path: "/Users/me/Doc/a"))
        XCTAssertTrue(CanonicalPath.contains(root: "/Users/me/Doc", path: "/Users/me/Doc"))
        XCTAssertTrue(CanonicalPath.contains(root: "/", path: "/anything"))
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
        XCTAssertTrue(calls().contains("--profile Mac restore /h/a --to /d/a"))
    }

    func testRestoreOfAnOlderVersionPassesItsUploadTime() async throws {
        let s = try store(status: json())
        await s.restore(path: "/h/a", to: "/d/a", backup: "Mac", version: 1765203600)
        XCTAssertTrue(calls().contains("--profile Mac restore /h/a --to /d/a --version 1765203600"), "\(calls())")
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

    func testSetSourcesRunsSourcesSetForTheBackupAndRefreshes() async throws {
        let s = try store(status: json())
        let outcome = await s.setSources(["/a", "/b c"], backup: "Mac")
        XCTAssertEqual(outcome, StatusStore.Message(text: "Folders saved", isError: false))
        // No service install: a running daemon notices the change itself.
        XCTAssertEqual(calls().filter { !$0.hasPrefix("status") }, ["--profile Mac sources set /a /b c"])
        XCTAssertEqual(statusCalls(), 1)
    }

    func testSetSourcesNeverEmptiesABackupAndShowsTheEnginesError() async throws {
        let s = try store(status: json(), fail: "sources set")
        let none = await s.setSources([], backup: "Mac")
        XCTAssertNil(none)
        XCTAssertTrue(calls().isEmpty)
        let failed = await s.setSources(["/a"], backup: "Mac")
        XCTAssertEqual(failed?.isError, true)
        XCTAssertTrue(failed?.text.contains("the server is unhappy") == true, failed?.text ?? "")
    }

    func testTakeOverRunsTheNamedBackupsTakeover() async throws {
        let s = try store(status: json())
        await s.takeOver(backup: "Mac")
        XCTAssertEqual(calls().filter { $0.contains("takeover") }, ["--profile Mac takeover"])
        XCTAssertEqual(s.message, StatusStore.Message(text: "This Mac now owns Mac", isError: false))
    }

    func testTakeOverIsAvailableWhileEverythingElseIsNot() async throws {
        let s = try store(status: """
        {"v":1,"daemon":{"running":true,"state":"idle"},"backups":[{"name":"Mac","registered":true,"destination":"glaze","sources":["/h"],"last_backup_at":1765203600,"health":[{"condition":"moved","kind":"problem","detail":"this backup belongs to another Mac"}]}]}
        """)
        await s.refresh()
        XCTAssertEqual(s.overall, .movedToAnotherMac(backup: "Mac"))
        XCTAssertFalse(s.canAct, "no Back Up Now for a backup that isn't ours")
        XCTAssertTrue(s.canTakeOver, "but the Take Over Backup… button must be live")
        let ok = try store(status: json())
        await ok.refresh()
        XCTAssertFalse(ok.canTakeOver)
    }

    func testTakeOverFailureShowsBzclientsError() async throws {
        let s = try store(status: json(), fail: "takeover")
        await s.takeOver(backup: "Mac")
        XCTAssertEqual(s.message, StatusStore.Message(text: "boom: the server is unhappy", isError: true))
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

        func stale(_ detail: String, backblaze: Bool = false) -> String {
            HealthProblem(condition: "stale", detail: detail).text(backblaze: backblaze)
        }
        XCTAssertEqual(stale("last complete backup 2d0h ago >24h"), "No backup for 2 days")
        XCTAssertEqual(stale("last complete backup 1d3h ago >26h"), "No backup for 27 hours")
        XCTAssertEqual(stale("last complete backup 30h05 ago >26h", backblaze: true), "No upload for 30 hours")
        XCTAssertEqual(stale("no completed backup in 3d4h since registration"), "No backup for 3 days")
        XCTAssertEqual(stale("no completed backup recorded", backblaze: true), "No completed upload yet")
        XCTAssertEqual(stale("something else"), "No recent backup")
        XCTAssertEqual(HealthProblem(condition: "rejected", detail: "3 file(s) rejected").text, "3 files couldn’t be uploaded")
        XCTAssertEqual(HealthProblem(condition: "rejected", detail: "1 file(s) rejected").text, "1 file couldn’t be uploaded")
        XCTAssertEqual(Strings.menuLines("one two three four", width: 9, maxLines: 2), ["one two", "three…"])
    }
}

/// A daemon left on an older engine by an update (docs/approach/app-updates.md#daemon-handover).
extension StoreBehaviourTests {
    func versioned(daemon: String?, engine: String?, running: Bool = true, sources: String = "[\"/h\"]") -> String {
        let d = daemon.map { ",\"version\":\"\($0)\"" } ?? ""
        let e = engine.map { "\"engine_version\":\"\($0)\"," } ?? ""
        return """
        {"v":1,\(e)"daemon":{"running":\(running),"state":"\(running ? "idle" : "stopped")"\(d)},"backups":[{"name":"Mac","registered":true,"destination":"glaze","sources":\(sources),"last_backup_at":1765203600}]}
        """
    }

    func testRestartsADaemonOnAnotherEngine() async throws {
        let s = try store(status: versioned(daemon: "0.1.0+900", engine: "0.1.1+901"))
        XCTAssertTrue(s.report == nil)
        await s.restartDaemonIfOutdated(appWasUpdated: false)
        XCTAssertTrue(calls().contains("service install"), "\(calls())")
        XCTAssertEqual(s.message?.text, Strings.daemonRestartedAfterUpdate)
    }

    func testLeavesADaemonOnTheSameEngineAloneEvenAfterAnUpdate() async throws {
        let s = try store(status: versioned(daemon: "0.1.1+901", engine: "0.1.1+901"))
        await s.restartDaemonIfOutdated(appWasUpdated: true)
        XCTAssertFalse(calls().contains("service install"), "\(calls())")
    }

    func testOlderEnginesFallBackToTheFirstLaunchAfterAnUpdate() async throws {
        let s = try store(status: versioned(daemon: nil, engine: nil))
        await s.restartDaemonIfOutdated(appWasUpdated: false)
        XCTAssertFalse(calls().contains("service install"), "\(calls())")
        await s.restartDaemonIfOutdated(appWasUpdated: true)
        XCTAssertTrue(calls().contains("service install"), "\(calls())")
    }

    func testLeavesAStoppedDaemonAlone() async throws {
        let s = try store(status: versioned(daemon: nil, engine: "0.1.1+901", running: false))
        await s.restartDaemonIfOutdated(appWasUpdated: true)
        XCTAssertFalse(calls().contains("service install"), "\(calls())")
    }

    func testLeavesUnfinishedSetupAlone() async throws {
        let s = try store(status: versioned(daemon: "0.1.0+900", engine: "0.1.1+901", sources: "[]"))
        await s.restartDaemonIfOutdated(appWasUpdated: true)
        XCTAssertFalse(calls().contains("service install"), "\(calls())")
    }
}
