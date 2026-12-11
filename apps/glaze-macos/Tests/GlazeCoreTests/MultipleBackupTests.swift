import XCTest
@testable import GlazeCore

final class MultipleBackupTests: XCTestCase {
    private let nas = BackupStatus(name: "home-nas", server: "https://nas.local", sources: ["/Users/me"],
                                   lastBackupAt: 1_765_000_000, label: "Home NAS", account: "anna@example.com")
    private let photos = BackupStatus(name: "photos", server: "https://offsite.example.com",
                                      sources: ["/Users/me/Pictures"], lastBackupAt: 1_765_000_000)

    private func report(_ backups: [BackupStatus], running: Bool = true) -> StatusReport {
        StatusReport(daemon: DaemonInfo(running: running, state: running ? "idle" : "stopped"), backups: backups)
    }

    func testLabelAndAccountDecode() throws {
        let json = #"{"backups":[{"name":"home-nas","label":"Home NAS","account":"anna@example.com","server":"https://nas.local"},{"name":"old"}]}"#
        let b = try StatusReport.decode(Data(json.utf8)).backups
        XCTAssertEqual(b[0].displayName, "Home NAS")
        XCTAssertEqual(b[0].account, "anna@example.com")
        XCTAssertEqual(b[0].destinationName, "nas.local")
        XCTAssertEqual(b[1].displayName, "old")
    }

    func testNewIDIsSafeAndUnused() {
        XCTAssertEqual(SetupCoordinator.newBackupID("Home NAS", taken: []), "Home-NAS")
        XCTAssertEqual(SetupCoordinator.newBackupID("Home NAS", taken: ["home-nas", "Home-NAS-2"]), "Home-NAS-3")
        XCTAssertEqual(SetupCoordinator.newBackupID("写真", taken: []), "backup")
        XCTAssertEqual(SetupCoordinator.newBackupID("-old Mac", taken: []), "old-Mac")
        XCTAssertEqual(SetupCoordinator.newBackupID("---", taken: []), "backup")
    }

    func testOverlap() {
        XCTAssertEqual(BackupStatus.overlap(of: "/Users/me/Pictures", in: [nas]), "Also in Home NAS")
        XCTAssertEqual(BackupStatus.overlap(of: "/Users/me", in: [photos]), "Partly in photos")
        XCTAssertNil(BackupStatus.overlap(of: "/Volumes/SSD", in: [nas, photos]))
    }

    func testOneUnfinishedBackupDoesNotBlockTheOthers() {
        let unfinished = BackupStatus(name: "new", sources: [], label: "New one")
        guard case .needsAttention(let text) = OverallState.derive(report: report([nas, unfinished])) else {
            return XCTFail("a working backup beside an unfinished one is not 'finish setup'")
        }
        XCTAssertEqual(text, "New one: No folders chosen yet")
        XCTAssertEqual(OverallState.derive(report: report([unfinished])), .needsSetupFinish(backup: "new"))
    }

    @MainActor func testAddingABackupNeedsAFreshNameAndKeepsTheRunningService() {
        let c = SetupCoordinator(runner: nil, backupName: "Test-Mac", homeFolder: "/h")
        XCTAssertTrue(c.resume(report: report([nas]), request: .addBackup(copyingFoldersFrom: nil), pending: nil))
        XCTAssertEqual(c.purpose, .addBackup)
        XCTAssertEqual(c.step, .signIn)
        XCTAssertTrue(c.folders.isEmpty)
        XCTAssertFalse(c.installsService)
        XCTAssertEqual(c.defaultDisplayName, "Backblaze")
        c.choice = .glazeServer
        c.serverURL = "https://nas.local"
        XCTAssertEqual(c.defaultDisplayName, "nas.local", "an empty name takes the destination's")
        c.email = "me@example.com"; c.password = "secret"
        c.signIn()
        XCTAssertEqual(c.backupName, "nas.local")
        XCTAssertEqual(c.displayName, "", "the default isn't written in: it follows the destination")
        c.choice = .backblaze
        XCTAssertEqual(c.effectiveName, "Backblaze")
        c.choice = .glazeServer
        c.email = "me@example.com"; c.password = "secret"
        XCTAssertTrue(c.canSignIn)
        c.displayName = "home nas"
        XCTAssertTrue(c.isNameTaken)
        XCTAssertFalse(c.canSignIn)
        c.displayName = "Offsite copy"
        c.signIn() // no engine here: only the naming happens
        XCTAssertEqual(c.backupName, "Offsite-copy")
        c.reset()
        XCTAssertEqual(c.backupName, "Test-Mac")
    }

    @MainActor func testCopyingStartsWithTheSameFolders() {
        let c = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h")
        c.resume(report: report([nas, photos]), request: .addBackup(copyingFoldersFrom: "photos"), pending: nil)
        XCTAssertEqual(c.displayName, "photos copy")
        XCTAssertEqual(c.folders, ["/Users/me/Pictures"])
    }

    @MainActor func testAnUnsavedKeyComesBeforeAddingAnother() {
        let c = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h")
        let pending = PendingRecoveryKey(key: "K", backup: "photos", origin: .rotation)
        c.resume(report: report([nas, photos]), request: .addBackup(copyingFoldersFrom: nil), pending: pending)
        XCTAssertEqual(c.step, .recoveryKey)
        XCTAssertEqual(c.purpose, .recoveryKey(backup: "photos"))
    }

    @MainActor func testAddingWithNoBackupIsOrdinarySetup() {
        let c = SetupCoordinator(runner: nil, backupName: "x", homeFolder: "/h")
        XCTAssertFalse(c.resume(report: report([]), request: .addBackup(copyingFoldersFrom: nil), pending: nil))
        XCTAssertEqual(c.purpose, .setup)
    }

    func testSigninPassesTheLabel() {
        let a = SigninSession.arguments(backup: "Home-NAS", server: "https://nas.local", email: "a@b.co", label: "Home NAS")
        XCTAssertEqual(a.last, "--label=Home NAS")
    }

    func testRemovalWarningMatchesWhatCanBeRestored() {
        XCTAssertTrue(Strings.removeBackupDetail(nas).contains("recovery key"))
        let bb = BackupStatus(name: "bb", destination: "backblaze", recovery: "unsupported", sources: ["/a"])
        XCTAssertFalse(Strings.removeBackupDetail(bb).contains("recovery key"))
        XCTAssertFalse(Strings.removeBackupDetail(bb).contains("backing up"))
    }

    @MainActor func testABackupWithAnUnsavedRecoveryKeyKeepsIt() async {
        let store = StatusStore(report: report([nas]),
                                pendingRecoveryKey: PendingRecoveryKey(key: "K", backup: "home-nas", origin: .setup))
        await store.removeBackup("home-nas")
        XCTAssertTrue(store.hasUnsavedRecoveryKey(for: "home-nas"))
        XCTAssertFalse(store.hasUnsavedRecoveryKey(for: "photos"))
    }
}
