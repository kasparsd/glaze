import XCTest
@testable import GlazeCore

/// The engine's own `kind`, the drive conditions, `full_disk_access`, and `last_complete_pass_at`.
final class HealthKindTests: XCTestCase {
    override func setUp() { Strings.displayLocale = Locale(identifier: "en_US") }

    func report(_ backup: String, running: Bool = true, state: String = "idle") throws -> StatusReport {
        let json = """
        {"v":1,"daemon":{"running":\(running),"state":"\(state)"},"backups":[\(backup)]}
        """
        return try StatusReport.decode(Data(json.utf8))
    }
    func backup(extra: String = "", health: String = "", pending: Int = 0, sources: String = "[\"/Users/me\"]",
                lastBackupAt: String = "1765203600") -> String {
        """
        {"name":"Mac","registered":true,"destination":"glaze","recovery":"ready","sources":\(sources),"files":10,"uploaded":10,
         "pending":\(pending),"rejected":0,"last_backup_at":\(lastBackupAt)\(extra),"health":[\(health)]}
        """
    }

    // MARK: kind

    func testEnginesKindWinsWhenPresent() {
        XCTAssertEqual(HealthProblem(condition: "stale", detail: "x", reportedKind: "progress").kind, .progress)
        XCTAssertEqual(HealthProblem(condition: "pending", detail: "x", reportedKind: "problem").kind, .problem)
        XCTAssertEqual(HealthProblem(condition: "brand_new", detail: "x", reportedKind: "info").kind, .informational)
        XCTAssertEqual(HealthProblem(condition: "brand_new", detail: "x", reportedKind: "problem").kind, .problem)
    }

    func testFallsBackToTheTableWithoutKindAndForUnknownKinds() {
        XCTAssertEqual(HealthProblem(condition: "pending").kind, .progress)
        XCTAssertEqual(HealthProblem(condition: "unverified").kind, .informational)
        XCTAssertEqual(HealthProblem(condition: "drive_absent").kind, .informational)
        XCTAssertEqual(HealthProblem(condition: "drives").kind, .problem)
        XCTAssertEqual(HealthProblem(condition: "never_heard_of_it").kind, .problem, "an unknown condition is never hidden")
        XCTAssertEqual(HealthProblem(condition: "pending", reportedKind: "from_the_future").kind, .progress, "unknown kind: classify by name")
        XCTAssertEqual(HealthProblem(condition: "unregistered", reportedKind: "problem").kind, .notSetUp)
    }

    func testKindIsDecodedFromTheStatusPayload() throws {
        let r = try report(backup(health: #"{"condition":"pending","kind":"progress","detail":"45 files waiting"},{"condition":"mystery","kind":"info","detail":"fyi"}"#))
        XCTAssertEqual(r.backups[0].health.map(\.reportedKind), ["progress", "info"])
        // an info entry from an unknown condition is not a problem
        XCTAssertTrue(r.backups[0].problems.isEmpty)
        XCTAssertEqual(OverallState.derive(report: r), .backedUp(lastBackupAt: Date(timeIntervalSince1970: 1765203600)))
    }

    func testAnUnknownProgressConditionDoesNotTurnTheMenuRed() throws {
        let r = try report(backup(health: #"{"condition":"reindexing","kind":"progress","detail":"rebuilding"}"#))
        if case .needsAttention = OverallState.derive(report: r) { XCTFail("progress is not a problem") }
    }

    // MARK: drives

    func testAbsentDriveIsACalmInfoLineAndStaysGreen() throws {
        let health = #"{"condition":"drive_absent","kind":"info","detail":"Photos SSD not connected for 3d0h; it backs up again when it is back (flagged after 7 day(s))"}"#
        let extra = #","absent_sources":[{"path":"/Volumes/Photos SSD","label":"Photos SSD","since":1765100000}]"#
        let r = try report(backup(extra: extra, health: health))
        let b = r.backups[0]
        XCTAssertEqual(b.absentDriveTexts, ["Photos SSD not connected \u{2014} will back up when plugged in"])
        XCTAssertTrue(b.problems.isEmpty, "info, not a problem")
        XCTAssertEqual(OverallState.derive(report: r), .backedUp(lastBackupAt: Date(timeIntervalSince1970: 1765203600)))
    }

    func testAbsentDriveWithoutAFriendlyLabelUsesTheFolderName() throws {
        let extra = #","absent_sources":[{"path":"/Volumes/Archive","label":"/Volumes/Archive","since":1}]"#
        XCTAssertEqual(try report(backup(extra: extra)).backups[0].absentDriveTexts,
                       ["Archive not connected \u{2014} will back up when plugged in"])
        let none = try report(backup(extra: #","absent_sources":[]"#))
        XCTAssertTrue(none.backups[0].absentDriveTexts.isEmpty)
    }

    func testDrivesIsAProblemAndNotRepeatedAsACalmLine() throws {
        let health = #"{"condition":"drives","kind":"problem","detail":"Photos SSD has not been connected for 8 days"}"#
        let extra = #","absent_sources":[{"path":"/Volumes/Photos SSD","label":"Photos SSD","since":1765100000},{"path":"/Volumes/Spare","label":"Spare","since":1765200000}]"#
        let r = try report(backup(extra: extra, health: health))
        XCTAssertEqual(OverallState.derive(report: r), .needsAttention("Photos SSD has not been connected for 8 days"))
        XCTAssertEqual(r.backups[0].absentDriveTexts, ["Spare not connected \u{2014} will back up when plugged in"],
                       "the overdue drive is the problem; only the other one is calm")
    }

    // MARK: Full Disk Access

    func testFullDiskAccessConditionIsFullDiskAccess() throws {
        let r = try report(backup(health: #"{"condition":"full_disk_access","kind":"problem","detail":"no access"}"#))
        XCTAssertEqual(OverallState.derive(report: r), .needsFullDiskAccess)
    }

    func testNewEngineEPERMUnreadableIsNotGuessedAsFullDiskAccess() throws {
        // The engine sends `kind` (and would send full_disk_access if it knew): don't second-guess it.
        let h = #"{"condition":"unreadable","kind":"problem","detail":"1204 files can't be read: first /Users/me/Library/Mail (Operation not permitted)"}"#
        let r = try report(backup(health: h))
        XCTAssertFalse(r.backups[0].hasPermissionProblem)
        XCTAssertEqual(OverallState.derive(report: r), .needsAttention("1,204 files couldn't be read"))
    }

    func testOlderEngineEPERMUnreadableStillMeansFullDiskAccess() throws {
        let h = #"{"condition":"unreadable","detail":"1204 files can't be read: first /Users/me/Library/Mail (Operation not permitted)"}"#
        XCTAssertEqual(OverallState.derive(report: try report(backup(health: h))), .needsFullDiskAccess)
        let other = #"{"condition":"unreadable","detail":"3 files can't be read: first /a (No such file or directory)"}"#
        XCTAssertEqual(OverallState.derive(report: try report(backup(health: other))), .needsAttention("3 files couldn't be read"))
    }

    // MARK: last_complete_pass_at

    func testBackedUpAgoFollowsTheLastCompletePass() throws {
        let r = try report(backup(extra: #","last_complete_pass_at":1765207000"#))
        XCTAssertEqual(OverallState.derive(report: r), .backedUp(lastBackupAt: Date(timeIntervalSince1970: 1765207000)))
        let now = Date(timeIntervalSince1970: 1765207000 + 300)
        XCTAssertEqual(r.backups[0].lastBackupText(now: now), "Backed up 5 minutes ago")
    }

    func testFallsBackToLastBackupAtWhenThereIsNoCompletePassField() throws {
        let r = try report(backup())
        XCTAssertEqual(OverallState.derive(report: r), .backedUp(lastBackupAt: Date(timeIntervalSince1970: 1765203600)))
        // null (the field exists, but no pass has finished) also falls back to the last upload
        let n = try report(backup(extra: #","last_complete_pass_at":null"#))
        XCTAssertEqual(n.backups[0].lastProtectedAt, 1765203600)
    }

    func testNoPassAndNoUploadIsAFirstBackup() throws {
        let r = try report(backup(extra: #","last_complete_pass_at":null"#, pending: 45, lastBackupAt: "null"))
        XCTAssertEqual(OverallState.derive(report: r), .firstBackup(filesLeft: 45))
    }
}
