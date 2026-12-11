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

        let scan = try run(bin, ["--data", data.path, "--profile", "x", "scan", src.path])
        XCTAssertEqual(scan.status, 0, scan.err)
        let status = try run(bin, ["--data", data.path, "status", "--all", "--json"])
        XCTAssertEqual(status.status, 0, status.err)

        let report = try StatusReport.decode(status.out)
        let conditions = Set(report.backups.flatMap(\.health).map(\.condition))
        XCTAssertTrue(conditions.contains("unregistered"), "got \(conditions)")
        XCTAssertTrue(conditions.contains("stale"), "got \(conditions)")
        XCTAssertEqual(OverallState.derive(report: report), .notSetUp)
    }

    // MARK: Read-only and edit commands against a backup that doesn't exist

    private func entries(_ url: URL) -> [String] {
        let fm = FileManager.default
        guard let e = fm.enumerator(atPath: url.path) else { return [] }
        return (e.allObjects as? [String] ?? []).sorted()
    }

    /// A typo (or an empty data directory) is a one-line "no such backup", never a panic, and never
    /// creates a profile: not for `ls`, `restore`, `sources set`, `takeover` or `recovery setup`.
    func testCommandsOnAMissingBackupFailCleanlyAndCreateNoProfile() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["GLAZE_BZCLIENT"] != nil, "GLAZE_BZCLIENT is set")
        let bin = try XCTUnwrap(realBinary(), "no target/debug/bzclient")
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("glaze-real-\(UUID().uuidString)")
        let data = root.appendingPathComponent("data"), src = root.appendingPathComponent("src")
        try fm.createDirectory(at: src, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: root) }

        let commands: [[String]] = [
            ["ls", "--json"], ["ls", "--under", src.path, "--json"],
            ["restore", src.path + "/a.txt", "--to", root.path + "/out.txt"],
            ["sources", "set", src.path], ["takeover"], ["recovery", "setup", "--json"],
        ]
        func check(_ label: String) throws {
            for c in commands {
                let r = try run(bin, ["--data", data.path, "--profile", "typo"] + c)
                XCTAssertNotEqual(r.status, 0, "\(label) \(c)")
                XCTAssertTrue(r.out.isEmpty, "\(label) \(c): nothing on stdout, got \(String(decoding: r.out, as: UTF8.self))")
                XCTAssertTrue(r.err.hasPrefix("error: no such backup \"typo\""), "\(label) \(c): \(r.err)")
                XCTAssertFalse(r.err.contains("panicked") || r.err.contains("RUST_BACKTRACE"), "\(label) \(c): \(r.err)")
                XCTAssertEqual(r.err.split(separator: "\n").count, 1, "\(label) \(c): one clean line")
            }
        }
        // 1. no data directory at all: still none afterwards
        try check("empty")
        XCTAssertFalse(fm.fileExists(atPath: data.path), "no data directory may be created")

        // 2. another backup exists: still only that one
        let scan = try run(bin, ["--data", data.path, "--profile", "x", "scan", src.path])
        XCTAssertEqual(scan.status, 0, scan.err)
        let before = entries(data)
        try check("with another backup")
        XCTAssertEqual(entries(data), before, "no profile for the typo")
        XCTAssertFalse(before.contains { $0.hasSuffix("typo") })
    }

    /// An existing backup with nothing uploaded lists no files; the app's catalog and models read the
    /// real output, including the new status fields.
    func testEmptyBackupListsNothingAndStatusCarriesTheNewFields() async throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["GLAZE_BZCLIENT"] != nil, "GLAZE_BZCLIENT is set")
        let bin = try XCTUnwrap(realBinary(), "no target/debug/bzclient")
        let fm = FileManager.default
        // Not the system temp folder: the engine's default exclusions skip it.
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../.build/glaze-real-\(UUID().uuidString)").standardizedFileURL
        let data = root.appendingPathComponent("data"), src = root.appendingPathComponent("src")
        try fm.createDirectory(at: src, withIntermediateDirectories: true)
        try "hello".write(to: src.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        defer { try? fm.removeItem(at: root) }
        XCTAssertEqual(try run(bin, ["--data", data.path, "--profile", "x", "scan", src.path]).status, 0)

        let catalog = RunnerRestoreCatalog(runner: BZClientRunner(binary: bin, dataDirectory: data))
        let all = try await catalog.files(backup: "x", under: src.path)
        XCTAssertTrue(all.isEmpty, "a scanned but never uploaded file isn't restorable yet")
        do { _ = try await catalog.files(backup: "typo", under: src.path); XCTFail("should throw") }
        catch { XCTAssertTrue((error as? RestoreFailure)?.message.contains("no such backup") == true, "\(error)") }

        // `sources set` records a folder that isn't there (an unplugged drive) and keeps going.
        let gone = root.appendingPathComponent("Gone Drive").path
        let set = try run(bin, ["--data", data.path, "--profile", "x", "sources", "set", src.path, gone])
        XCTAssertEqual(set.status, 0, set.err)
        let status = try run(bin, ["--data", data.path, "status", "--all", "--json"])
        let report = try StatusReport.decode(status.out)
        let b = try XCTUnwrap(report.backups.first { $0.name == "x" })
        XCTAssertEqual(b.sources.count, 2)
        XCTAssertEqual(b.absentSources.map(\.path).map { ($0 as NSString).lastPathComponent }, ["Gone Drive"])
        XCTAssertNil(b.lastCompletePassAt)
        XCTAssertFalse(b.health.isEmpty)
        XCTAssertTrue(b.health.allSatisfy { $0.reportedKind != nil }, "the engine sends `kind` on every entry: \(b.health)")
        XCTAssertEqual(b.health.first { $0.condition == "pending" }?.reportedKind, "progress")
    }
}
