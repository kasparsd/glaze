import XCTest
@testable import BackblazeKit

/// Wire-shape checks for the production flow against literals from docs/protocol/capture-log.md.
final class LiveWireTests: XCTestCase {
    let when = Date(timeIntervalSince1970: 1_796_684_316)   // 2026-12-07 22:58:36 UTC

    func testFguidMatchesCapturedLayout() throws {
        let hguid = String(repeating: "a", count: 24)
        let fg = try LiveWire.fguid(hguid: hguid, cvt: "c000_v0001418_t0012", date: when)
        XCTAssertEqual(fg, "4_h\(hguid)_f0000000000000000_d20261207_m225836_c000_v0001418_t0012")
        XCTAssertEqual(fg.count, 83)
        XCTAssertThrowsError(try LiveWire.fguid(hguid: "XYZ", cvt: "c000_v0001418_t0012"))
    }

    func testCvtAndNqhost() throws {
        let cvt = try LiveWire.parseCvt("c000_v0000666_t6666")
        XCTAssertEqual(cvt.cluster, "000"); XCTAssertEqual(cvt.vault, "0000666"); XCTAssertEqual(cvt.target, "6666")
        XCTAssertEqual(LiveWire.nqhost(machineId12: "0123456789ab", date: when), "0123456789ab_2026_12_07")
        XCTAssertEqual(LiveWire.hexASCII("ab_1"), "61625f31")
        let h = LiveWire.generateHguid()
        XCTAssertEqual(h.count, 24); XCTAssertTrue(h.allSatisfy(\.isHexDigit))
    }

    func testXmlAttributes() {
        let xml = #"<?xml version="1.0" encoding="UTF-8" ?><content><response result="true" reason="none" bz_upload_url="https://pod-000-0666-00.backblaze.com" bz_auth_token="1_x" bz_cvt="c000_v0000666_t6666"/></content>"#
        let a = LiveWire.xmlAttributes(xml)
        XCTAssertEqual(a["result"], "true")
        XCTAssertEqual(a["bz_upload_url"], "https://pod-000-0666-00.backblaze.com")
        XCTAssertEqual(a["bz_cvt"], "c000_v0000666_t6666")
        XCTAssertNil(a["version"])   // the <?xml …?> prolog must not be picked up
    }

    func testSha1KnownVector() {
        XCTAssertEqual(LiveWire.sha1(Data("abc".utf8)).map { String(format: "%02x", $0) }.joined(),
                       "a9993e364706816aba3e25717850c26c9cd0d89d")
    }

    func testBzffChunkRoundTrip() throws {
        let hguid = String(repeating: "b", count: 24)
        let payload = Data((0..<1000).map { UInt8($0 & 0xff) })
        let chunk = try LiveWire.encodeBzffChunk(.init(typeDigit: 0, hguid: hguid, fileId: 0x0e,
                                                       timestamp: "20261207225836", payload: payload, trailer: Data([1, 2, 3, 4])))
        // 80-byte ASCII header, then payload, "bzend", 4-byte trailer
        XCTAssertEqual(String(decoding: [UInt8](chunk)[0..<80], as: UTF8.self),
                       "bzff320_\(hguid)000000000000000e20261207225836000000-------_n___")
        XCTAssertEqual(chunk.count, 80 + payload.count + 5 + 4)
        let d = try LiveWire.decodeBzffChunk(chunk)
        XCTAssertEqual(d.typeDigit, 0)
        XCTAssertEqual(d.hguid, hguid)
        XCTAssertEqual(d.fileId, 0x0e)
        XCTAssertEqual(d.timestamp, "20261207225836")
        XCTAssertEqual(d.payload, payload)
        XCTAssertEqual(d.trailer, Data([1, 2, 3, 4]))
    }

    func testChunkingModel() throws {
        // bzff payload = 1 flag byte + ciphertext (whole 16-byte blocks); payload ≡ 1 (mod 16).
        let ct = Data(count: 3882 * 16)                       // the standard chunk ciphertext length
        let payload = try LiveWire.framePayload(flag: 0, ciphertext: ct)
        XCTAssertEqual(payload.count, 62113)
        XCTAssertEqual(payload.count % 16, 1)
        XCTAssertEqual(payload[0], 0)
        XCTAssertThrowsError(try LiveWire.framePayload(flag: 0, ciphertext: Data(count: 17)))  // not 16-aligned
        XCTAssertEqual(LiveWire.stdChunkCiphertext, 62112)
        XCTAssertEqual(LiveWire.chunkOverhead, 90)

        // large files split into standard-size plaintext chunks, remainder last; reassembly by order.
        let cp = LiveWire.stdChunkCiphertext - 16             // 62096
        XCTAssertEqual(LiveWire.planChunks(plaintextSize: 100), [100])
        XCTAssertEqual(LiveWire.planChunks(plaintextSize: cp), [cp])
        XCTAssertEqual(LiveWire.planChunks(plaintextSize: cp + 10), [cp, 10])
        XCTAssertEqual(LiveWire.planChunks(plaintextSize: 2 * cp), [cp, cp])
    }

    func testJamcrc32KnownVector() {
        // CRC-32("123456789") = 0xCBF43926; JAMCRC = ~that = 0x340BC6D9.
        XCTAssertEqual(LiveWire.jamcrc32(Data("123456789".utf8)), 0x340B_C6D9)
        XCTAssertEqual(LiveWire.jamcrc32(Data()), 0xFFFF_FFFF)
    }

    func testBzmany2RoundTrip() throws {
        let hguid = String(repeating: "b", count: 24)
        let cvt = "c000_v0001418_t0012"
        let batch = try LiveWire.fguid(hguid: hguid, cvt: cvt, date: when)            // fileId 0
        // upload payload shape: flag + IV(16) + AES-CBC ciphertext + 0x71 terminator
        let payloads = [try LiveWire.frameUploadPayload(ivAndCiphertext: Data(count: 32)),
                        try LiveWire.frameUploadPayload(ivAndCiphertext: Data((0..<48).map { UInt8($0 & 0xff) }))]
        let entries = try payloads.enumerated().map { (i, p) in
            try LiveWire.buildBzffChunk(typeDigit: i == 0 ? 0 : 1, hguid: hguid, fileId: UInt64(0x1234 + i),
                                        timestamp: "20261207225836", payload: p)
        }
        let body = try LiveWire.encodeBzmany2(fguid: batch, entries: entries)

        // header layout
        XCTAssertEqual(String(decoding: [UInt8](body)[0..<16], as: UTF8.self), "bz_many_files_2" + "0")
        XCTAssertEqual(String(decoding: [UInt8](body)[16..<99], as: UTF8.self), batch)
        XCTAssertEqual(String(decoding: [UInt8](body)[99..<103], as: UTF8.self), "0002")          // count hex4
        XCTAssertEqual(String(decoding: [UInt8](body)[103..<111], as: UTF8.self), String(format: "%08x", body.count))

        let dec = try LiveWire.decodeBzmany2(body)
        XCTAssertTrue(dec.indexSha1Valid)
        XCTAssertEqual(dec.fguid, batch)
        XCTAssertEqual(dec.entries.map(\.fileId), [0x1234, 0x1235])
        XCTAssertEqual(dec.entries.map(\.chunk), entries.map(\.chunk))
        // each chunk's JAMCRC trailer verifies, the index SHA-1 is the WHOLE chunk, and the
        // bzff32x round-trips (type digit 0 for the lead, 1 for the rest)
        for e in dec.entries { XCTAssertTrue(LiveWire.verifyBzffTrailer(e.chunk)) }
        XCTAssertEqual(dec.entries[0].contentSha1, LiveWire.sha1(dec.entries[0].chunk))
        XCTAssertEqual(try LiveWire.decodeBzffChunk(dec.entries[0].chunk).typeDigit, 0)
        XCTAssertEqual(try LiveWire.decodeBzffChunk(dec.entries[1].chunk).typeDigit, 1)
        XCTAssertEqual(try LiveWire.decodeBzffChunk(dec.entries[1].chunk).payload, payloads[1])
    }

    func testUploadPayloadTerminator() throws {
        let body = Data(count: 32)
        let p = try LiveWire.frameUploadPayload(ivAndCiphertext: body)
        XCTAssertEqual(p.count, 1 + 32 + 1)
        XCTAssertEqual(p.first, LiveWire.bzffFlag)
        XCTAssertEqual(p.last, 0x71)
        XCTAssertTrue(LiveWire.payloadIsTerminated(p))
        XCTAssertFalse(LiveWire.payloadIsTerminated(try LiveWire.framePayload(flag: 0x7d, ciphertext: body)))
        XCTAssertThrowsError(try LiveWire.frameUploadPayload(ivAndCiphertext: Data(count: 17)))
    }

    private func sampleBatch() throws -> Data {
        let hguid = String(repeating: "b", count: 24)
        let p = try LiveWire.frameUploadPayload(ivAndCiphertext: Data(count: 32))
        let entries = try (0..<2).map { i in
            try LiveWire.buildBzffChunk(typeDigit: i == 0 ? 0 : 1, hguid: hguid, fileId: UInt64(0x10 + i),
                                        timestamp: "20261207225836", payload: p)
        }
        return try LiveWire.encodeBzmany2(fguid: try LiveWire.fguid(hguid: hguid, cvt: "c000_v0001418_t0012", date: when),
                                          entries: entries)
    }

    func testDecodeBzmany2RejectsTruncationAndTrailingBytes() throws {
        let body = try sampleBatch()
        XCTAssertNoThrow(try LiveWire.decodeBzmany2(body))
        for cut in [0, 1, 50, 110, 111, 150, body.count - 1] {
            XCTAssertThrowsError(try LiveWire.decodeBzmany2(body.prefix(cut)), "prefix \(cut)")
        }
        var longer = body; longer.append(0)
        XCTAssertThrowsError(try LiveWire.decodeBzmany2(longer))
    }

    func testDecodeBzmany2RejectsHostileFields() throws {
        let body = try sampleBatch()
        let fguid = try LiveWire.decodeBzmany2(body).fguid
        var hostileCount = body; hostileCount.replaceSubrange(99..<103, with: Data("ffff".utf8))
        XCTAssertThrowsError(try LiveWire.decodeBzmany2(hostileCount))
        var badHex = body; badHex.replaceSubrange(99..<103, with: Data("00zz".utf8))
        XCTAssertThrowsError(try LiveWire.decodeBzmany2(badHex))
        var badLen = body; badLen.replaceSubrange(111 + 16..<111 + 24, with: Data("ffffffff".utf8))
        XCTAssertThrowsError(try LiveWire.decodeBzmany2(badLen))
        // every single-byte flip either throws or is caught by an integrity check; never traps
        for i in stride(from: 0, to: body.count, by: 7) {
            var m = body; m[m.startIndex + i] ^= 0xff
            if let d = try? LiveWire.decodeBzmany2(m) {
                let intact = d.indexSha1Valid && d.entries.allSatisfy { LiveWire.verifyBzffTrailer($0.chunk) && LiveWire.sha1($0.chunk) == $0.contentSha1 }
                XCTAssertFalse(intact && d.fguid == fguid, "flip at \(i) went unnoticed")
            }
        }
    }

    func testDecodeBzffChunkValidatesHeader() throws {
        let hguid = String(repeating: "c", count: 24)
        let good = try LiveWire.buildBzffChunk(typeDigit: 1, hguid: hguid, fileId: 7, timestamp: "20261207225836",
                                               payload: Data([0x7d, 0x71])).chunk
        XCTAssertEqual(try LiveWire.decodeBzffChunk(good).typeDigit, 1)
        func mutate(_ i: Int, _ c: String) -> Data { var d = good; d[d.startIndex + i] = UInt8(ascii: Unicode.Scalar(c)!); return d }
        XCTAssertThrowsError(try LiveWire.decodeBzffChunk(mutate(6, "2")))    // type digit > 1
        XCTAssertThrowsError(try LiveWire.decodeBzffChunk(mutate(8, "C")))    // uppercase hguid
        XCTAssertThrowsError(try LiveWire.decodeBzffChunk(mutate(40, "g")))   // non-hex fileId
        XCTAssertThrowsError(try LiveWire.decodeBzffChunk(mutate(50, "x")))   // non-digit timestamp
        XCTAssertThrowsError(try LiveWire.decodeBzffChunk(good.prefix(80)))
        XCTAssertFalse(LiveWire.verifyBzffTrailer(Data([1, 2])))             // n < 4 must not trap
    }

    func testMultipart() {
        let mp = LiveWire.multipart(fields: [("hguid", "abc"), ("cluster_num", "000")])
        XCTAssertTrue(mp.contentType.hasPrefix("multipart/form-data; boundary="))
        let s = String(data: mp.body, encoding: .utf8)!
        XCTAssertTrue(s.contains("name=\"hguid\"\r\n\r\nabc\r\n"))
        XCTAssertTrue(s.hasSuffix("--\r\n"))
    }
}
