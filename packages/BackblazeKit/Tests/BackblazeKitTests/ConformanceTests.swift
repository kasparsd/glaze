import XCTest
@testable import BackblazeKit

/// Reproduces the shared cross-language vectors in conformance/vectors/ byte-for-byte.
/// They are generated from the canonical TS codec; the Rust client checks the same files.
/// Set GLAZE_CONFORMANCE_DIR to point elsewhere (e.g. when the package is built out of tree).
final class ConformanceTests: XCTestCase {
    static var vectorsDir: URL {
        if let dir = ProcessInfo.processInfo.environment["GLAZE_CONFORMANCE_DIR"] {
            return URL(fileURLWithPath: dir, isDirectory: true)
        }
        // <repo>/packages/BackblazeKit/Tests/BackblazeKitTests/ConformanceTests.swift → <repo>
        return URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("conformance/vectors", isDirectory: true)
    }

    func testVectorsReproduce() throws {
        let files = try FileManager.default.contentsOfDirectory(at: Self.vectorsDir, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "json" }.sorted { $0.path < $1.path }
        XCTAssertFalse(files.isEmpty, "no vectors in \(Self.vectorsDir.path)")
        for url in files {
            let name = url.lastPathComponent
            let v = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
            let inputs = try XCTUnwrap(v["inputs"] as? [String: Any])
            let expected = try XCTUnwrap(v["expected"] as? [String: Any])
            let hguid = try XCTUnwrap(inputs["hguid"] as? String)
            let ts = try XCTUnwrap(inputs["timestamp"] as? String)
            let when = Date(timeIntervalSince1970: try XCTUnwrap(inputs["fguid_unix_seconds"] as? Double))
            let fguid = try LiveWire.fguid(hguid: hguid, cvt: try XCTUnwrap(inputs["cvt"] as? String), date: when)
            XCTAssertEqual(fguid, expected["fguid"] as? String, "\(name): fguid")

            let rawEntries = try XCTUnwrap(inputs["entries"] as? [[String: Any]])
            let entries = try rawEntries.map { e in
                try LiveWire.buildBzffChunk(typeDigit: try XCTUnwrap(e["type_digit"] as? Int), hguid: hguid,
                                            fileId: try XCTUnwrap(UInt64(try XCTUnwrap(e["file_id_hex"] as? String), radix: 16)),
                                            timestamp: ts, payload: try Self.unhex(try XCTUnwrap(e["payload_hex"] as? String)))
            }
            let wantChunks = try XCTUnwrap(expected["chunks"] as? [[String: Any]])
            XCTAssertEqual(entries.count, wantChunks.count, "\(name): chunk count")
            for (k, (e, want)) in zip(entries, wantChunks).enumerated() {
                XCTAssertEqual(Self.hex(e.chunk), want["chunk_hex"] as? String, "\(name): chunk \(k)")
                XCTAssertEqual(Self.hex(e.contentSha1), want["content_sha1_hex"] as? String, "\(name): chunk \(k) sha1")
            }
            let batch = try LiveWire.encodeBzmany2(fguid: fguid, entries: entries)
            XCTAssertEqual(Self.hex(batch), expected["batch_hex"] as? String, "\(name): batch bytes")

            let prim = try XCTUnwrap(v["primitives"] as? [String: Any])
            XCTAssertEqual(String(LiveWire.jamcrc32(Data("123456789".utf8)), radix: 16), prim["jamcrc32_123456789"] as? String)
            XCTAssertEqual(String(LiveWire.jamcrc32(Data()), radix: 16), prim["jamcrc32_empty"] as? String)
        }
    }

    static func hex(_ d: Data) -> String { d.map { String(format: "%02x", $0) }.joined() }
    static func unhex(_ s: String) throws -> Data {
        let b = Array(s.utf8)
        guard b.count % 2 == 0 else { throw BZError.format("odd hex") }
        var out = Data(capacity: b.count / 2)
        for i in stride(from: 0, to: b.count, by: 2) {
            guard let v = UInt8(String(decoding: b[i..<(i + 2)], as: UTF8.self), radix: 16) else { throw BZError.format("bad hex") }
            out.append(v)
        }
        return out
    }
}
