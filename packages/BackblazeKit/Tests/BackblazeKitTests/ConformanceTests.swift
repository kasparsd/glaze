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
            .filter { $0.pathExtension == "json" && $0.lastPathComponent.hasPrefix("bzmany2-") }.sorted { $0.path < $1.path }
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

            let ftp = try XCTUnwrap(v["bzftp"] as? [String: Any])
            let body = try Self.unhex(XCTUnwrap(ftp["body_hex"] as? String))
            let frame = try Self.unhex(XCTUnwrap(ftp["frame_hex"] as? String))
            XCTAssertEqual(BzFtp.encodeBzftp(body), frame)
            let decoded = try BzFtp.decodeBzftp(frame)
            XCTAssertTrue(decoded.sha1Valid)
            XCTAssertEqual(decoded.body, body)

            try assertRejected(ftp["invalid"]) { try BzFtp.decodeBzftp($0).sha1Valid }
            try assertRejected(v["invalid_batches"]) { try LiveWire.decodeBzmany2($0).indexSha1Valid }
            try assertRejected(v["invalid_chunks"]) { bytes in
                let chunk = try LiveWire.decodeBzffChunk(bytes)
                return LiveWire.payloadIsTerminated(chunk.payload) && LiveWire.verifyBzffTrailer(bytes)
            }

            let prim = try XCTUnwrap(v["primitives"] as? [String: Any])
            XCTAssertEqual(String(LiveWire.jamcrc32(Data("123456789".utf8)), radix: 16), prim["jamcrc32_123456789"] as? String)
            XCTAssertEqual(String(LiveWire.jamcrc32(Data()), radix: 16), prim["jamcrc32_empty"] as? String)
        }
    }

    func testBzDoneLinesReproduce() throws {
        let url = Self.vectorsDir.appendingPathComponent("bzdone-v5.json")
        let v = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        for c in try XCTUnwrap(v["lines"] as? [[String: Any]]) {
            let label = try XCTUnwrap(c["label"] as? String)
            let x = try XCTUnwrap(c["fields"] as? [String: Any])
            let chunkObj = try XCTUnwrap(x["chunk"] as? [String: Any])
            let n = chunkObj["n"] as? Int ?? 0
            let chunk: BzDone.Chunk
            switch chunkObj["kind"] as? String {
            case "whole": chunk = .whole
            case "part": chunk = .part(n)
            case "reassembly": chunk = .reassembly(n)
            default: chunk = .none
            }
            func hexU64(_ k: String) -> UInt64? { (x[k] as? String).flatMap { UInt64($0, radix: 16) } }
            func decU64(_ k: String) -> UInt64? { (x[k] as? String).flatMap { UInt64($0) } }
            let line = BzDone.Line(
                action: try XCTUnwrap(BzDone.Action(rawValue: try XCTUnwrap(x["action"] as? String))),
                flags: try XCTUnwrap(x["flags"] as? String), timestamp: try XCTUnwrap(x["timestamp"] as? String),
                fguid: try XCTUnwrap(x["fguid"] as? String), thread: try XCTUnwrap(x["thread"] as? String),
                fileId: try XCTUnwrap(hexU64("file_id_hex")), chunk: chunk, sha1: x["sha1_hex"] as? String,
                createMs: decU64("create_ms"), modMs: decU64("mod_ms"), chunkFileId: hexU64("chunk_file_id_hex"),
                size: try XCTUnwrap(decU64("size")), path: try XCTUnwrap(x["path"] as? String))
            let text = try XCTUnwrap(c["line"] as? String)
            XCTAssertEqual(try line.encode(), text, "\(label): encode")
            XCTAssertEqual(try BzDone.Line.parse(text), line, "\(label): parse")
            XCTAssertEqual(BzDone.fileName(timestamp: line.timestamp), c["file_name"] as? String, "\(label): file name")
        }
        for c in try XCTUnwrap(v["invalid"] as? [[String: Any]]) {
            let text = try XCTUnwrap(c["line"] as? String)
            XCTAssertThrowsError(try BzDone.Line.parse(text), "accepted invalid line: \(c["label"] ?? "")")
        }
    }

    private func assertRejected(_ vectors: Any?, by validate: (Data) throws -> Bool) throws {
        for (name, hex) in try XCTUnwrap(vectors as? [String: String]) {
            let bytes = try Self.unhex(hex)
            XCTAssertFalse((try? validate(bytes)) ?? false, "accepted invalid vector \(name)")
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
