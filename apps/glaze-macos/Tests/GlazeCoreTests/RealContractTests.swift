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

    func run(_ bin: URL, _ args: [String]) throws -> (status: Int32, out: Data, err: String) {
        let p = Process()
        p.executableURL = bin
        p.arguments = args
        let out = Pipe(), err = Pipe()
        p.standardOutput = out; p.standardError = err; p.standardInput = FileHandle.nullDevice
        try p.run()
        let o = out.fileHandleForReading.readDataToEndOfFile()
        let e = err.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        return (p.terminationStatus, o, String(decoding: e, as: UTF8.self))
    }

    /// A scanned but never registered backup reports `unregistered` and `stale`: the app says "not set up".
    func testUnregisteredBackupWithRealConditionsIsNotSetUp() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["GLAZE_BZCLIENT"] != nil, "GLAZE_BZCLIENT is set")
        let bin = try XCTUnwrap(realBinary(), "no target/debug/bzclient")
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("glaze-real-\(UUID().uuidString)")
        let data = root.appendingPathComponent("data"), src = root.appendingPathComponent("src")
        try fm.createDirectory(at: data, withIntermediateDirectories: true)
        try fm.createDirectory(at: src, withIntermediateDirectories: true)
        try "hello".write(to: src.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        defer { try? fm.removeItem(at: root) }

        let scan = try run(bin, ["--data", data.path, "--backup", "x", "scan", src.path])
        XCTAssertEqual(scan.status, 0, scan.err)
        let status = try run(bin, ["--data", data.path, "status", "--all", "--json"])
        XCTAssertEqual(status.status, 0, status.err)

        let report = try StatusReport.decode(status.out)
        let conditions = Set(report.backups.flatMap(\.health).map(\.condition))
        XCTAssertTrue(conditions.contains("unregistered"), "got \(conditions)")
        XCTAssertTrue(conditions.contains("stale"), "got \(conditions)")
        XCTAssertEqual(OverallState.derive(report: report), .notSetUp)
    }
}
