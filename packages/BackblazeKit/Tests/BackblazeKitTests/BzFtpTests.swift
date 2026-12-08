import XCTest
@testable import BackblazeKit

/// Mirrors packages/protocol-ts/src/bzftp-verify.ts (synthetic round-trip + zip-URL parse).
final class BzFtpTests: XCTestCase {
    func testBzftpRoundTripsAndVerifies() throws {
        let body = Data("PK\u{03}\u{04} pretend-zip payload \u{00}\u{01}\u{02}".utf8)
        let framed = BzFtp.encodeBzftp(body)
        XCTAssertEqual(Data([UInt8](framed)[0..<BzFtp.prelude.count]), BzFtp.prelude, "prelude present")
        let dec = try BzFtp.decodeBzftp(framed)
        XCTAssertEqual(dec.body, body, "body round-trips")
        XCTAssertTrue(dec.sha1Valid, "postlude SHA-1 valid")
    }

    func testBzftpDetectsBodyTampering() throws {
        let body = Data("PK\u{03}\u{04} pretend-zip payload \u{00}\u{01}\u{02}".utf8)
        var bad = framedBytes(body)
        bad[BzFtp.prelude.count] ^= 0xff
        XCTAssertFalse(try BzFtp.decodeBzftp(Data(bad)).sha1Valid, "tamper detected")
    }

    func testBzftpRejectsMalformedFrames() {
        XCTAssertThrowsError(try BzFtp.decodeBzftp(Data("too short".utf8)))
        let body = Data("hello".utf8)
        var noPre = framedBytes(body); noPre[0] = UInt8(ascii: "X")
        XCTAssertThrowsError(try BzFtp.decodeBzftp(Data(noPre)))
        var badPost = framedBytes(body); badPost[badPost.count - 1] = UInt8(ascii: "X")
        XCTAssertThrowsError(try BzFtp.decodeBzftp(Data(badPost)))
    }

    func testParsesLiveZipRestoreUrl() throws {
        let r = try BzFtp.parseRestoreZipUrl(
            "https://f000.backblazeb2.com/file/b2-zipRestoreStorage-000/11d477a0a7315929a5220212/"
            + "1472221258748202612080730586281573/6fec21d12740_2026_12_07.zip"
            + "?Authorization=3_X_Y_Z_000_W_0100_dnld")
        XCTAssertEqual(r.host, "f000.backblazeb2.com")
        XCTAssertEqual(r.bucket, "b2-zipRestoreStorage-000")
        XCTAssertEqual(r.hguid, "11d477a0a7315929a5220212")
        XCTAssertEqual(r.restoreId, "1472221258748202612080730586281573")
        XCTAssertEqual(r.name, "6fec21d12740_2026_12_07.zip")
        XCTAssertEqual(r.tokenKind, "3")
    }

    func testPercentDecodesNameAndRejectsNonFileUrls() throws {
        let r = try BzFtp.parseRestoreZipUrl(
            "https://f000.backblazeb2.com/file/b2-zipRestoreStorage-000/h/1/my%20backup.zip?Authorization=3_a_dnld")
        XCTAssertEqual(r.name, "my backup.zip")
        XCTAssertThrowsError(try BzFtp.parseRestoreZipUrl("https://x/notfile/a/b/c/d"))
    }

    private func framedBytes(_ body: Data) -> [UInt8] { [UInt8](BzFtp.encodeBzftp(body)) }
}
