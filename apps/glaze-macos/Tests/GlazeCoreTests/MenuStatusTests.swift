import XCTest
@testable import GlazeCore

final class MenuStatusTests: XCTestCase {
    let now = Date(timeIntervalSince1970: 1_765_207_200)
    func at(_ ago: Double) -> Double { now.timeIntervalSince1970 - ago }
    func status(_ backups: [BackupStatus], working: Bool = false, daemon: DaemonInfo = DaemonInfo()) -> MenuStatus {
        let r = StatusReport(daemon: daemon, backups: backups)
        return MenuStatus(overall: OverallState.derive(report: r), backups: backups, daemonWorking: working, now: now)
    }

    func testHealthyBackupIsOneLineUnderTheHeadlineWithNoDetail() {
        let s = status([BackupStatus(name: "Mac", sources: ["/h"], files: 10, uploaded: 10, lastBackupAt: at(300))])
        XCTAssertNil(s.detail)
        XCTAssertEqual(s.rows.map(\.title), ["Mac · Backed up 5 minutes ago"])
        XCTAssertTrue(s.rows[0].problems.isEmpty)
    }

    func testFullDiskAccessIsNotRepeatedUnderTheBackup() {
        let b = BackupStatus(name: "Mac", sources: ["/h"], files: 10, uploaded: 5, pending: 5, lastBackupAt: at(3600),
                             health: [HealthProblem(condition: "full_disk_access", detail: "macOS is blocking access to Mail", reportedKind: "problem")])
        let s = status([b])
        XCTAssertNil(s.detail)
        XCTAssertTrue(s.rows[0].problems.isEmpty)
        XCTAssertEqual(s.rows[0].title, "Mac · Backed up 1 hour ago · 5 files waiting")
    }

    func testAnotherProblemBesideFullDiskAccessStillShowsOnItsOwnLine() {
        let b = BackupStatus(name: "Mac", sources: ["/h"], lastBackupAt: at(60),
                             health: [HealthProblem(condition: "full_disk_access", detail: "x", reportedKind: "problem"),
                                      HealthProblem(condition: "unreadable", detail: "/h/x: no such file", reportedKind: "problem")])
        let s = status([b])
        XCTAssertEqual(s.rows[0].problems.count, 1)
    }

    func testNeedsAttentionSaysTheReasonOnceUnderTheBackup() {
        let b = BackupStatus(name: "Mac", sources: ["/h"], lastBackupAt: at(60),
                             health: [HealthProblem(condition: "unreadable", detail: "/h/x: no such file", reportedKind: "problem")])
        let s = status([b])
        XCTAssertNil(s.detail)
        XCTAssertEqual(s.rows[0].problems.count, 1)
    }

    func testDetailStaysWhenItAddsSomething() {
        XCTAssertEqual(status([BackupStatus(name: "Mac", sources: ["/h"], lastBackupAt: at(60))],
                              daemon: DaemonInfo(state: "paused")).detail, "Resume to keep your files protected")
        let s = status([BackupStatus(name: "Mac", sources: [], lastBackupAt: nil)], daemon: DaemonInfo(running: false, state: "stopped"))
        XCTAssertEqual(s.detail, "Choose the folders to back up to start")
    }

    func testProgressReplacesTheWaitingCountWhileWorking() {
        let b = BackupStatus(name: "Mac", sources: ["/h"], files: 100, uploaded: 40, pending: 60, lastBackupAt: nil,
                             health: [HealthProblem(condition: "pending", detail: "first backup in progress", reportedKind: "progress")])
        let s = status([b], working: true, daemon: DaemonInfo(state: "uploading"))
        XCTAssertEqual(s.rows[0].title, "Mac · Not backed up yet · 40% done")
        XCTAssertNil(s.detail)
    }

    func testBackblazeRowsSayUploadedNeverBackedUp() {
        let never = BackupStatus(name: "bb", destination: "backblaze", recovery: "unsupported", sources: ["/h"], lastBackupAt: nil)
        let done = BackupStatus(name: "bb", destination: "backblaze", recovery: "unsupported", sources: ["/h"], lastBackupAt: at(1500))
        XCTAssertEqual(MenuStatus.line(never, daemonWorking: false, now: now), "Nothing uploaded yet")
        XCTAssertEqual(MenuStatus.line(done, daemonWorking: false, now: now), "Uploaded 25 minutes ago")
    }
}
