import XCTest
@testable import GlazeCore

/// Runs the real, locally built bzclient and decodes its output with the app's models, to catch drift.
/// Skipped when `GLAZE_BZCLIENT` is set (other tests use fakes) or `target/debug/bzclient` is missing.
final class RealContractTests: XCTestCase {
    func realBinary() -> URL? {
        let fm = FileManager.default
        let relative = URL(fileURLWithPath: "../../target/debug/bzclient", relativeTo: URL(fileURLWithPath: fm.currentDirectoryPath)).standardizedFileURL
        // Fallback: derive from this file's location (apps/glaze-macos/Tests/GlazeCoreTests/).
        let fromSource = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("../../target/debug/bzclient").standardizedFileURL
        return [relative, fromSource].first { fm.isExecutableFile(atPath: $0.path) }
    }

    func testStatusAllJsonDecodesWithAppModels() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["GLAZE_BZCLIENT"] != nil, "GLAZE_BZCLIENT is set")
        let bin = try XCTUnwrap(realBinary(), "no target/debug/bzclient")
        let data = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-real-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: data) }

        let p = Process()
        p.executableURL = bin
        p.arguments = ["--data", data.path, "status", "--all", "--json"]
        let out = Pipe(), err = Pipe()
        p.standardOutput = out; p.standardError = err; p.standardInput = FileHandle.nullDevice
        try p.run()
        let outData = out.fileHandleForReading.readDataToEndOfFile()
        let errData = err.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        XCTAssertEqual(p.terminationStatus, 0, String(decoding: errData, as: UTF8.self))

        let report = try StatusReport.decode(outData)
        XCTAssertEqual(report.v, 1)
        XCTAssertNotNil(report.daemon, "status --json should report the daemon")
        XCTAssertEqual(report.daemon?.running, false, "no daemon runs in a fresh data dir")
        // A fresh data dir has nothing registered: the app shows the set-up state.
        XCTAssertTrue(report.backups.filter(\.isRegistered).isEmpty)
        XCTAssertEqual(OverallState.derive(report: report), .notSetUp)
    }
}
