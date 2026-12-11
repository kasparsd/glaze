import XCTest
@testable import GlazeCore

extension BackupStatus {
    /// Test builder: a set-up backup (it has folders) unless a test says otherwise.
    static func fx(name: String, registered: Bool? = true, destination: String? = "glaze", recovery: String? = "ready",
                   sources: [String] = ["/h"], pending: Int = 0, lastBackupAt: Double? = nil,
                   health: [HealthProblem] = []) -> BackupStatus {
        BackupStatus(name: name, registered: registered, destination: destination, recovery: recovery,
                     sources: sources, pending: pending, lastBackupAt: lastBackupAt, health: health)
    }
}

final class StateAndStringTests: XCTestCase {
    let now = Date(timeIntervalSince1970: 1_765_207_200)
    override func setUp() { Strings.displayLocale = Locale(identifier: "en_US") }
    func ago(_ s: Double) -> Double { now.timeIntervalSince1970 - s }
    func report(_ d: DaemonInfo, _ b: [BackupStatus]) -> StatusReport { StatusReport(daemon: d, backups: b) }
    func report(_ b: [BackupStatus]) -> StatusReport { StatusReport(daemon: DaemonInfo(), backups: b) }

    func testBackedUp() {
        let r = report([BackupStatus.fx(name: "a", lastBackupAt: ago(300)), BackupStatus.fx(name: "b", lastBackupAt: ago(60))])
        XCTAssertEqual(OverallState.derive(report: r), .backedUp(lastBackupAt: Date(timeIntervalSince1970: ago(60))))
    }

    func testBackedUpIgnoresPendingHealth() {
        let b = BackupStatus.fx(name: "a", pending: 3, lastBackupAt: ago(5), health: [HealthProblem(condition: "pending")])
        guard case .backedUp = OverallState.derive(report: report([b])) else { return XCTFail() }
    }

    func testBackingUp() {
        let r = report(DaemonInfo(state: "uploading"), [BackupStatus.fx(name: "a", pending: 40, lastBackupAt: ago(60)),
                                                        BackupStatus.fx(name: "b", pending: 5, lastBackupAt: ago(60))])
        XCTAssertEqual(OverallState.derive(report: r), .backingUp(filesLeft: 45))
        XCTAssertEqual(OverallState.derive(report: r).detail(now: now), "45 files left")
        XCTAssertEqual(OverallState.backingUp(filesLeft: 1).detail(now: now), "1 file left")
        XCTAssertEqual(OverallState.backingUp(filesLeft: 0).detail(now: now), "Looking for changes…")
        let scanning = report(DaemonInfo(state: "scanning"), [BackupStatus.fx(name: "a")])
        XCTAssertEqual(OverallState.derive(report: scanning), .backingUp(filesLeft: 0))
    }

    func testPaused() {
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(state: "paused", paused: true), [BackupStatus.fx(name: "a")])), .paused)
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(state: "idle", paused: true), [BackupStatus.fx(name: "a")])), .paused)
    }

    func testNeedsAttention() {
        let one = BackupStatus.fx(name: "a", health: [HealthProblem(condition: "fda", detail: "Needs Full Disk Access")])
        XCTAssertEqual(OverallState.derive(report: report([one])), .needsAttention("Needs Full Disk Access"))
        let two = BackupStatus.fx(name: "a", health: [HealthProblem(condition: "fda", detail: "Needs Full Disk Access"),
                                                   HealthProblem(condition: "stale", detail: "No backup for 9 days")])
        XCTAssertEqual(OverallState.derive(report: report([two])), .needsAttention("Needs Full Disk Access (and 1 more)"))
        let err = report(DaemonInfo(lastError: "disk full"), [BackupStatus.fx(name: "a")])
        XCTAssertEqual(OverallState.derive(report: err), .needsAttention("disk full"))
        XCTAssertEqual(OverallState.derive(report: nil, fetchError: "boom"), .needsAttention("boom"))
    }

    func testBackblazeWithOnlyUnverifiedIsUploaded() {
        let b = BackupStatus.fx(name: "a", destination: "backblaze", lastBackupAt: ago(60), health: [
            HealthProblem(condition: "unverified", detail: "Backblaze destination: restore is unverified")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .uploadedToBackblaze(lastUploadAt: Date(timeIntervalSince1970: ago(60))))
    }

    func testCatalogIsAProblem() {
        let b = BackupStatus.fx(name: "a", lastBackupAt: ago(60),
                             health: [HealthProblem(condition: "catalog", detail: "recovery catalog publication pending for 1h")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsAttention("recovery catalog publication pending for 1h"))
        let bare = BackupStatus.fx(name: "a", lastBackupAt: ago(60), health: [HealthProblem(condition: "catalog")])
        XCTAssertEqual(OverallState.derive(report: report([bare])), .needsAttention("Recovery catalog not published"))
    }

    func testStaleIsAProblem() {
        let b = BackupStatus.fx(name: "a", health: [HealthProblem(condition: "stale", detail: "last backup 2d0h ago >24h")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsAttention("last backup 2d0h ago >24h"))
    }

    func testRecoveryHasASpecificMessage() {
        let b = BackupStatus.fx(name: "a", health: [HealthProblem(condition: "recovery", detail: "recovery key not set up (data key escrowed with server)")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsAttention("Recovery key not set up"))
    }

    func testUnknownConditionIsAProblemWithItsDetail() {
        let b = BackupStatus.fx(name: "a", health: [HealthProblem(condition: "future_thing", detail: "something new broke")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsAttention("something new broke"))
    }

    func testUnregisteredConditionIsNotSetUp() {
        let b = BackupStatus.fx(name: "a", registered: nil, health: [HealthProblem(condition: "unregistered", detail: "host not registered")])
        XCTAssertEqual(OverallState.derive(report: report([b])), .notSetUp)
    }

    func testNotSetUp() {
        XCTAssertEqual(OverallState.derive(report: nil), .notSetUp)
        XCTAssertEqual(OverallState.derive(report: report([])), .notSetUp)
        XCTAssertEqual(OverallState.derive(report: report([BackupStatus.fx(name: "a", registered: false)])), .notSetUp)
    }

    func testDaemonStopped() {
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(running: false, state: "stopped"), [BackupStatus.fx(name: "a")])), .daemonStopped)
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(running: false, state: "idle"), [BackupStatus.fx(name: "a")])), .daemonStopped)
    }

    func testStateHasDistinctSymbols() {
        let all: [OverallState] = [.backedUp(lastBackupAt: nil), .backingUp(filesLeft: 1), .paused,
                                   .needsAttention("x"), .notSetUp, .daemonStopped,
                                   .uploadedToBackblaze(lastUploadAt: nil), .needsFullDiskAccess,
                                   .firstBackup(filesLeft: 1), .backedUpAndUploaded(lastBackupAt: nil, lastUploadAt: nil),
                                   .movedToAnotherMac(backup: "a"), .needsSetupFinish(backup: "a")]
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
        let b = BackupStatus.fx(name: "a", destination: "backblaze", recovery: "unsupported", lastBackupAt: ago(60))
        XCTAssertEqual(b.destinationNote, "Running alongside Backblaze (verification pending)")
        XCTAssertNil(BackupStatus.fx(name: "a", destination: "glaze").destinationNote)

        // Nothing we can show may tell the user to stop, quit, remove or replace Backblaze.
        let states: [OverallState] = [.backedUp(lastBackupAt: nil), .backingUp(filesLeft: 2), .paused,
                                      .needsAttention("x"), .notSetUp, .daemonStopped,
                                      .uploadedToBackblaze(lastUploadAt: nil), .needsFullDiskAccess,
                                      .firstBackup(filesLeft: 1), .backedUpAndUploaded(lastBackupAt: nil, lastUploadAt: nil),
                                      .movedToAnotherMac(backup: "a"), .needsSetupFinish(backup: "a")]
        var texts = states.flatMap { [$0.headline, $0.detail(now: now)] }
        texts += [b.destinationNote ?? "", b.lastBackupText(now: now), Strings.signinCommand, Strings.serviceCommand]
        for t in texts.map({ $0.lowercased() }) {
            for bad in ["quit backblaze", "uninstall", "stop backblaze", "remove backblaze", "turn off backblaze", "replace backblaze", "cancel backblaze"] {
                XCTAssertFalse(t.contains(bad), "\(t) contains \(bad)")
            }
        }
    }

    func testBackblazeOnlyIsNeverGreen() {
        let bb = BackupStatus.fx(name: "bb", destination: "backblaze", recovery: "unsupported", lastBackupAt: ago(1500))
        let s = OverallState.derive(report: report([bb]))
        XCTAssertEqual(s, .uploadedToBackblaze(lastUploadAt: Date(timeIntervalSince1970: ago(1500))))
        XCTAssertEqual(s.headline, "Uploaded to Backblaze")
        XCTAssertEqual(s.detail(now: now), "Uploaded 25 minutes ago · Backblaze app still protects this Mac")
        XCTAssertNotEqual(s.symbolName, "checkmark.circle.fill")
        // Mixed: never green, even when the Glaze backup is fine (I8).
        let g = BackupStatus.fx(name: "g", destination: "glaze", lastBackupAt: ago(60))
        XCTAssertEqual(OverallState.derive(report: report([bb, g])),
                       .backedUpAndUploaded(lastBackupAt: Date(timeIntervalSince1970: ago(60)),
                                            lastUploadAt: Date(timeIntervalSince1970: ago(1500))))
        // A Glaze backup that never completed isn't "backed up" whatever sits beside it.
        let gNone = BackupStatus.fx(name: "g", destination: "glaze", lastBackupAt: nil)
        XCTAssertEqual(OverallState.derive(report: report([bb, gNone])), .firstBackup(filesLeft: 0))
    }

    func testFullDiskAccessDerivation() {
        func state(_ h: HealthProblem) -> OverallState {
            OverallState.derive(report: report([BackupStatus.fx(name: "a", lastBackupAt: ago(5), health: [h])]))
        }
        // The dedicated condition from the engine.
        XCTAssertEqual(state(HealthProblem(condition: "full_disk_access")), .needsFullDiskAccess)
        // Until then: only an unreadable whose detail says EPERM.
        XCTAssertEqual(state(HealthProblem(condition: "unreadable", detail: "1,204 files can't be read (Operation not permitted)")), .needsFullDiskAccess)
        XCTAssertEqual(state(HealthProblem(condition: "unreadable", detail: "3 files: EPERM")), .needsFullDiskAccess)
        // Other unreadable errors, and other conditions that merely mention permission, are not FDA.
        XCTAssertEqual(state(HealthProblem(condition: "unreadable", detail: "1,204 files can't be read (Input/output error)")),
                       .needsAttention("1,204 files couldn't be read"))
        XCTAssertEqual(state(HealthProblem(condition: "unreadable")), .needsAttention("Some files couldn't be read"))
        XCTAssertEqual(state(HealthProblem(condition: "other", detail: "Operation not permitted")), .needsAttention("Operation not permitted"))
        XCTAssertEqual(state(HealthProblem(condition: "other", detail: "Permission denied")), .needsAttention("Permission denied"))
        XCTAssertEqual(OverallState.needsFullDiskAccess.headline, "Glaze needs Full Disk Access")
        XCTAssertEqual(state(HealthProblem(condition: "stale", detail: "No backup for 9 days")), .needsAttention("No backup for 9 days"))
        XCTAssertEqual(Strings.privacySettingsURL.absoluteString, "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
    }

    func testFullDiskAccessHintNamesGlazeOnly() {
        XCTAssertEqual(Strings.fullDiskAccessHint,
                       "In Privacy & Security → Full Disk Access, turn on Glaze. If Glaze isn't listed, click + and choose Glaze from Applications.")
        XCTAssertFalse(Strings.fullDiskAccessHint.contains("bzclient"), "the daemon binary can't be picked in the FDA picker")
    }

    // MARK: I4

    func testNoCompletedBackupIsProgressWhilePendingOrRunning() {
        let stale = HealthProblem(condition: "stale", detail: "no completed backup recorded")
        let pending = HealthProblem(condition: "pending", detail: "9 files waiting")
        // files waiting, daemon idle
        let waiting = BackupStatus.fx(name: "a", pending: 9, health: [stale, pending])
        XCTAssertEqual(OverallState.derive(report: report([waiting])), .firstBackup(filesLeft: 9))
        // a backup running
        let running = report(DaemonInfo(state: "scanning"), [BackupStatus.fx(name: "a", health: [stale])])
        XCTAssertEqual(OverallState.derive(report: running), .firstBackup(filesLeft: 0))
        // wording: header and subtitle add information, not repeat
        let s = OverallState.firstBackup(filesLeft: 45)
        XCTAssertEqual(s.headline, "First backup in progress")
        XCTAssertEqual(s.detail(now: now), "45 files left")
        XCTAssertEqual(OverallState.firstBackup(filesLeft: 0).detail(now: now), "Getting ready…")
        // the row doesn't show the stale line as a warning
        XCTAssertEqual(waiting.problemTexts(daemonWorking: false), [])
        XCTAssertEqual(BackupStatus.fx(name: "a", health: [stale]).problemTexts(daemonWorking: true), [])
        // idle, nothing pending: it really is stuck, so it stays a problem
        let stuck = BackupStatus.fx(name: "a", health: [stale])
        XCTAssertEqual(OverallState.derive(report: report([stuck])), .needsAttention("no completed backup recorded"))
        // a stale line for a backup that HAS completed before is a real problem
        let old = BackupStatus.fx(name: "a", pending: 3, lastBackupAt: ago(9 * 86400),
                                  health: [HealthProblem(condition: "stale", detail: "last backup 9d ago >24h")])
        XCTAssertEqual(OverallState.derive(report: report([old])), .needsAttention("last backup 9d ago >24h"))
    }

    func testMovedAndFullDiskAccessConditionsAreProblems() {
        XCTAssertTrue(HealthProblem(condition: "moved").isProblem)
        XCTAssertTrue(HealthProblem(condition: "full_disk_access").isProblem)
        XCTAssertTrue(HealthProblem(condition: "brand_new_condition").isProblem, "unknown conditions stay problems")
        let b = BackupStatus.fx(name: "Mac", lastBackupAt: ago(60), health: [HealthProblem(condition: "moved", detail: "registered by host X")])
        let s = OverallState.derive(report: report([b]))
        XCTAssertEqual(s, .movedToAnotherMac(backup: "Mac"))
        XCTAssertEqual(s.headline, "This backup belongs to another Mac")
        XCTAssertEqual(b.problemTexts, ["This backup belongs to another Mac"])
    }

    // MARK: I8

    func testGreenRequiresEveryBackupToBeGlazeAndHealthy() {
        let g = BackupStatus.fx(name: "g", lastBackupAt: ago(60))
        let bb = BackupStatus.fx(name: "bb", destination: "backblaze", recovery: "unsupported", lastBackupAt: ago(120))
        guard case .backedUp = OverallState.derive(report: report([g])) else { return XCTFail() }
        let mixed = OverallState.derive(report: report([g, bb]))
        guard case .backedUpAndUploaded = mixed else { return XCTFail("\(mixed)") }
        XCTAssertNotEqual(mixed.symbolName, "checkmark.circle.fill")
        XCTAssertEqual(mixed.headline, "Backed up to your server")
        XCTAssertEqual(mixed.detail(now: now), "Backed up 1 minute ago · Uploaded to Backblaze 2 minutes ago")
        // an unhealthy Glaze backup beside a Backblaze one is a problem, not a mix
        let sick = BackupStatus.fx(name: "g", lastBackupAt: ago(60), health: [HealthProblem(condition: "rejected", detail: "3 files rejected")])
        XCTAssertEqual(OverallState.derive(report: report([sick, bb])), .needsAttention("g: 3 files rejected"))
    }

    func testBackUpNowWordingNeverSaysBackupForBackblaze() {
        XCTAssertEqual(Strings.backUpNowFinished(anyBackblaze: false), "Backup finished")
        XCTAssertEqual(Strings.backUpNowFinished(anyBackblaze: true), "Upload finished")
    }

    func testSetupDoneTitleForBackblazeSaysUploading() {
        XCTAssertEqual(Strings.setupDoneTitle(backblaze: false), "Glaze is backing up in the background.")
        XCTAssertEqual(Strings.setupDoneTitle(backblaze: true), "Glaze is uploading in the background.")
    }

    // MARK: Setup resume states

    func testRegisteredBackupWithoutFoldersNeedsSetupFinish() {
        let b = BackupStatus.fx(name: "Mac", sources: [])
        let s = OverallState.derive(report: report(DaemonInfo(running: false, state: "stopped"), [b]))
        XCTAssertEqual(s, .needsSetupFinish(backup: "Mac"), "not 'Glaze backups are stopped'")
        XCTAssertEqual(OverallState.derive(report: report([b])), .needsSetupFinish(backup: "Mac"))
        // with folders and a stopped daemon, Start Glaze Backups is right
        let c = BackupStatus.fx(name: "Mac", sources: ["/h"])
        XCTAssertEqual(OverallState.derive(report: report(DaemonInfo(running: false, state: "stopped"), [c])), .daemonStopped)
    }

    // MARK: Polish

    func testUIStringsUseTheEllipsisCharacter() {
        let states: [OverallState] = [.backedUp(lastBackupAt: nil), .backingUp(filesLeft: 0), .backingUp(filesLeft: 3), .firstBackup(filesLeft: 0),
                                      .paused, .needsFullDiskAccess, .movedToAnotherMac(backup: "a"), .needsAttention("x"),
                                      .notSetUp, .needsSetupFinish(backup: "a"), .daemonStopped,
                                      .uploadedToBackblaze(lastUploadAt: nil),
                                      .backedUpAndUploaded(lastBackupAt: nil, lastUploadAt: nil)]
        for t in states.flatMap({ [$0.headline, $0.detail(now: now)] }) + [Strings.recoveryKeyNotSavedDetail, Strings.menuBarHint] {
            XCTAssertFalse(t.contains("..."), t)
        }
        XCTAssertEqual(OverallState.backingUp(filesLeft: 3).headline, "Backing up…")
    }

    func testHeaderTitleAndSubtitleDoNotRepeat() {
        for n in [0, 1, 45] {
            let s = OverallState.backingUp(filesLeft: n)
            XCTAssertFalse(s.detail(now: now).lowercased().hasPrefix("backing up"))
        }
    }

    func testFolderDisplay() {
        XCTAssertEqual(Strings.folderDisplay("/Users/me", home: "/Users/me"), "Home folder")
        XCTAssertEqual(Strings.folderDisplay("/Users/me/Documents", home: "/Users/me"), "~/Documents")
        XCTAssertEqual(Strings.folderDisplay("/Volumes/Photos", home: "/Users/me"), "/Volumes/Photos")
    }

    func testRecoveryKeyFileHasTheKeyAndNoSurprises() {
        let t = Strings.recoveryKeyFileContents(key: "ABCD-EFGH", backup: "Mac", server: "backup.example.com")
        XCTAssertTrue(t.contains("Key: ABCD-EFGH"))
        XCTAssertTrue(t.contains("Backup: Mac"))
        XCTAssertTrue(t.hasSuffix("\n"))
    }

    func testPendingKeyNeverPrintsItself() {
        let k = PendingRecoveryKey(key: "SECRET-KEY-DONT-LOG", backup: "Mac", origin: .setup)
        XCTAssertFalse("\(k)".contains("SECRET"))
        XCTAssertFalse(String(reflecting: k).contains("SECRET"))
    }
}
