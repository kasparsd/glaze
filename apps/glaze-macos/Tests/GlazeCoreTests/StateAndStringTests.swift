import XCTest
@testable import GlazeCore

final class StateAndStringTests: XCTestCase {
    let now = Date(timeIntervalSince1970: 1_765_207_200)
    func ago(_ s: Double) -> Double { now.timeIntervalSince1970 - s }
    func report(_ d: DaemonInfo, _ b: [BackupStatus]) -> StatusReport { StatusReport(daemon: d, backups: b) }
    func report(_ b: [BackupStatus]) -> StatusReport { StatusReport(daemon: DaemonInfo(), backups: b) }

    func testBackedUp() {
        let r = report([BackupStatus(name: "a", lastBackupAt: ago(300)), BackupStatus(name: "b", lastBackupAt: ago(60))])
        XCTAssertEqual(OverallState.derive(report: r), .backedUp(lastBackupAt: Date(timeIntervalSince1970: ago(60))))
    }

    func testBackedUpIgnoresPendingHealth() {
        let b = BackupStatus(name: "a", pending: 3, lastBackupAt: ago(5), health: [HealthProblem(condition: "pending")])
        guard case .backedUp = OverallState.derive(report: report([b])) else { return XCTFail() }
    }

    func testBackingUp() {
        let r = report(DaemonInfo(state: "uploading"), [BackupStatus(name: "a", pending: 40), BackupStatus(name: "b", pending: 5)])
        XCTAssertEqual(OverallState.derive(report: r), .backingUp(filesLeft: 45))
        XCTAssertEqual(OverallState.derive(report: r).detail(now: now), "Backing up — 45 files left")
        XCTAssertEqual(OverallState.backingUp(filesLeft: 1).detail(now: now), "Backing up — 1 file left")
        let scanning = report(DaemonInfo(state: "scanning"), [BackupStatus(name: "a")])
        XCTAssertEqual(OverallState.derive(report: scanning), .backingUp(filesLeft: 0))
    }

    func testPaused() {
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(state: "paused", paused: true), [BackupStatus(name: "a")])), .paused)
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(state: "idle", paused: true), [BackupStatus(name: "a")])), .paused)
    }

    func testNeedsAttention() {
        let one = BackupStatus(name: "a", health: [HealthProblem(condition: "fda", detail: "Needs Full Disk Access")])
        XCTAssertEqual(OverallState.derive(report: report([one])), .needsAttention("Needs Full Disk Access"))
        let two = BackupStatus(name: "a", health: [HealthProblem(condition: "fda", detail: "Needs Full Disk Access"),
                                                   HealthProblem(condition: "stale", detail: "No backup for 9 days")])
        XCTAssertEqual(OverallState.derive(report: report([two])), .needsAttention("Needs Full Disk Access (and 1 more)"))
        let err = report(DaemonInfo(lastError: "disk full"), [BackupStatus(name: "a")])
        XCTAssertEqual(OverallState.derive(report: err), .needsAttention("disk full"))
        XCTAssertEqual(OverallState.derive(report: nil, fetchError: "boom"), .needsAttention("boom"))
    }

    func testBackblazeWithOnlyUnverifiedIsUploaded() {
        let b = BackupStatus(name: "a", destination: "backblaze", lastBackupAt: ago(60), health: [
            HealthProblem(condition: "unverified", detail: "Backblaze destination: restore is unverified")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .uploadedToBackblaze(lastUploadAt: Date(timeIntervalSince1970: ago(60))))
    }

    func testCatalogIsAProblem() {
        let b = BackupStatus(name: "a", lastBackupAt: ago(60),
                             health: [HealthProblem(condition: "catalog", detail: "recovery catalog publication pending for 1h")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsAttention("recovery catalog publication pending for 1h"))
        let bare = BackupStatus(name: "a", lastBackupAt: ago(60), health: [HealthProblem(condition: "catalog")])
        XCTAssertEqual(OverallState.derive(report: report([bare])), .needsAttention("Recovery catalog not published"))
    }

    func testStaleIsAProblem() {
        let b = BackupStatus(name: "a", health: [HealthProblem(condition: "stale", detail: "last backup 2d0h ago >24h")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsAttention("last backup 2d0h ago >24h"))
    }

    func testRecoveryHasASpecificMessage() {
        let b = BackupStatus(name: "a", health: [HealthProblem(condition: "recovery", detail: "recovery key not set up (data key escrowed with server)")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsAttention("Recovery key not set up"))
    }

    func testUnknownConditionIsAProblemWithItsDetail() {
        let b = BackupStatus(name: "a", health: [HealthProblem(condition: "future_thing", detail: "something new broke")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsAttention("something new broke"))
    }

    func testUnregisteredConditionIsNotSetUp() {
        let b = BackupStatus(name: "a", registered: nil, health: [HealthProblem(condition: "unregistered", detail: "host not registered")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .notSetUp)
    }

    func testNotSetUp() {
        XCTAssertEqual(OverallState.derive(report: nil), .notSetUp)
        XCTAssertEqual(OverallState.derive(report: report([])), .notSetUp)
        XCTAssertEqual(OverallState.derive(report: report([BackupStatus(name: "a", registered: false)])), .notSetUp)
    }

    func testDaemonStopped() {
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(running: false, state: "stopped"), [BackupStatus(name: "a")])), .daemonStopped)
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(running: false, state: "idle"), [BackupStatus(name: "a")])), .daemonStopped)
    }

    func testStateHasDistinctSymbols() {
        let all: [OverallState] = [.backedUp(lastBackupAt: nil), .backingUp(filesLeft: 1), .paused,
                                   .needsAttention("x"), .notSetUp, .daemonStopped,
                                   .uploadedToBackblaze(lastUploadAt: nil), .needsFullDiskAccess]
        XCTAssertEqual(Set(all.map(\.symbolName)).count, all.count)
    }

    func testRelativeTime() {
        func s(_ secs: Double) -> String { Strings.relativeTime(from: now.addingTimeInterval(-secs), now: now) }
        XCTAssertEqual(s(5), "just now")
        XCTAssertEqual(s(60), "1 minute ago")
        XCTAssertEqual(s(300), "5 minutes ago")
        XCTAssertEqual(s(3600), "1 hour ago")
        XCTAssertEqual(s(3 * 3600 + 5), "3 hours ago")
        XCTAssertEqual(s(86400 + 1), "yesterday")
        XCTAssertEqual(s(3 * 86400), "3 days ago")
        XCTAssertEqual(s(45 * 86400), "1 month ago")
        XCTAssertEqual(s(800 * 86400), "2 years ago")
        XCTAssertEqual(Strings.lastBackup(Date(timeIntervalSince1970: ago(300)), now: now), "Backed up 5 minutes ago")
        XCTAssertEqual(Strings.lastBackup(nil, now: now), "Not backed up yet")
        XCTAssertEqual(OverallState.backedUp(lastBackupAt: Date(timeIntervalSince1970: ago(300))).detail(now: now), "Backed up 5 minutes ago")
    }

    func testBackblazeSafetyWording() {
        let b = BackupStatus(name: "a", destination: "backblaze", recovery: "unsupported", lastBackupAt: ago(60))
        XCTAssertEqual(b.destinationNote, "Running alongside Backblaze (verification pending)")
        XCTAssertNil(BackupStatus(name: "a", destination: "glaze").destinationNote)

        // Nothing we can show may tell the user to stop, quit, remove or replace Backblaze.
        let states: [OverallState] = [.backedUp(lastBackupAt: nil), .backingUp(filesLeft: 2), .paused,
                                      .needsAttention("x"), .notSetUp, .daemonStopped,
                                      .uploadedToBackblaze(lastUploadAt: nil), .needsFullDiskAccess]
        var texts = states.flatMap { [$0.headline, $0.detail(now: now)] }
        texts += [b.destinationNote ?? "", b.lastBackupText(now: now), Strings.signinCommand, Strings.serviceCommand]
        for t in texts.map({ $0.lowercased() }) {
            for bad in ["quit backblaze", "uninstall", "stop backblaze", "remove backblaze", "turn off backblaze", "replace backblaze", "cancel backblaze"] {
                XCTAssertFalse(t.contains(bad), "\(t) contains \(bad)")
            }
        }
    }

    func testBackblazeOnlyIsNeverGreen() {
        let bb = BackupStatus(name: "bb", destination: "backblaze", recovery: "unsupported", lastBackupAt: ago(1500))
        let s = OverallState.derive(report: report([bb]))
        XCTAssertEqual(s, .uploadedToBackblaze(lastUploadAt: Date(timeIntervalSince1970: ago(1500))))
        XCTAssertEqual(s.headline, "Uploaded to Backblaze")
        XCTAssertEqual(s.detail(now: now), "Uploaded 25 minutes ago · Backblaze app still protects this Mac")
        XCTAssertNotEqual(s.symbolName, "checkmark.circle.fill")
        // Mixed: green only when a glaze backup has uploaded.
        let g = BackupStatus(name: "g", destination: "glaze", lastBackupAt: ago(60))
        guard case .backedUp = OverallState.derive(report: report([bb, g])) else { return XCTFail() }
        let gNone = BackupStatus(name: "g", destination: "glaze", lastBackupAt: nil)
        guard case .uploadedToBackblaze = OverallState.derive(report: report([bb, gNone])) else { return XCTFail() }
    }

    func testFullDiskAccessDerivation() {
        func state(_ h: HealthProblem) -> OverallState {
            OverallState.derive(report: report([BackupStatus(name: "a", lastBackupAt: ago(5), health: [h])]))
        }
        XCTAssertEqual(state(HealthProblem(condition: "unreadable")), .needsFullDiskAccess)
        XCTAssertEqual(state(HealthProblem(condition: "other", detail: "Operation not permitted")), .needsFullDiskAccess)
        XCTAssertEqual(state(HealthProblem(condition: "other", detail: "Permission denied")), .needsFullDiskAccess)
        XCTAssertEqual(OverallState.needsFullDiskAccess.headline, "Glaze needs Full Disk Access")
        XCTAssertEqual(state(HealthProblem(condition: "stale", detail: "No backup for 9 days")), .needsAttention("No backup for 9 days"))
        XCTAssertEqual(Strings.privacySettingsURL.absoluteString, "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
        XCTAssertEqual(Strings.fullDiskAccessHint, "Add Glaze (and bzclient) in Full Disk Access, then click Back Up Now.")
    }
}
