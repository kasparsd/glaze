import XCTest
@testable import GlazeCore

let documentedJSON = """
{
  "v": 1,
  "daemon": {"running": true, "pid": 4242, "state": "idle", "paused": false,
              "started_at": 1765200000, "last_error": null},
  "backups": [
    {"name": "default", "registered": true, "server": "https://backup.example.com",
     "destination": "glaze",
     "recovery": "ready",
     "sources": ["/Users/me"],
     "files": 120345, "uploaded": 120300, "pending": 45, "rejected": 0,
     "last_backup_at": 1765203600,
     "health": [{"condition": "pending", "detail": "45 files waiting"}]}
  ]
}
"""

final class ModelTests: XCTestCase {
    func testDecodesDocumentedExample() throws {
        let r = try StatusReport.decode(Data(documentedJSON.utf8))
        XCTAssertEqual(r.v, 1)
        XCTAssertEqual(r.daemon?.pid, 4242)
        XCTAssertEqual(r.daemon?.state, "idle")
        XCTAssertNil(r.daemon?.lastError)
        XCTAssertEqual(r.daemon?.startedAt, 1765200000)
        let b = try XCTUnwrap(r.backups.first)
        XCTAssertEqual(b.name, "default")
        XCTAssertEqual(b.server, "https://backup.example.com")
        XCTAssertEqual(b.destination, "glaze")
        XCTAssertEqual(b.recovery, "ready")
        XCTAssertEqual(b.sources, ["/Users/me"])
        XCTAssertEqual(b.files, 120345)
        XCTAssertEqual(b.pending, 45)
        XCTAssertEqual(b.lastBackupAt, 1765203600)
        XCTAssertEqual(b.health, [HealthProblem(condition: "pending", detail: "45 files waiting")])
        XCTAssertTrue(b.problems.isEmpty, "pending is progress, not a problem")
        XCTAssertEqual(b.pendingText, "45 files waiting")
    }

    func testIgnoresUnknownFieldsAndMissingOptionals() throws {
        let json = """
        {"v": 2, "future": {"x": 1},
         "daemon": {"running": false, "state": "stopped", "new_field": [1,2]},
         "backups": [{"name": "photos", "brand_new": true, "last_backup_at": null,
                      "health": [{"condition": "x_y", "extra": 1}]}]}
        """
        let r = try StatusReport.decode(Data(json.utf8))
        XCTAssertEqual(r.v, 2)
        XCTAssertNil(r.daemon?.pid)
        let b = try XCTUnwrap(r.backups.first)
        XCTAssertNil(b.server)
        XCTAssertNil(b.destination)
        XCTAssertNil(b.lastBackupAt)
        XCTAssertEqual(b.files, 0)
        XCTAssertEqual(b.sources, [])
        XCTAssertTrue(b.isRegistered)
        XCTAssertEqual(b.problemTexts, ["x y"])
    }

    func testEmptyObjectDecodes() throws {
        let r = try StatusReport.decode(Data("{}".utf8))
        XCTAssertTrue(r.backups.isEmpty)
        XCTAssertNil(r.daemon)
    }
}
