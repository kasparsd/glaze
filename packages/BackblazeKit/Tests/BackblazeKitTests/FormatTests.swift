import XCTest
@testable import BackblazeKit

final class FormatTests: XCTestCase {

    func testBzffRoundTrip() throws {
        let fek = BZCrypto.randomBytes(16)
        let iv = BZCrypto.randomBytes(16)
        let plaintext = Data("the quick brown fox".utf8)
        let cipher = try BZCrypto.aesEncrypt(plaintext, key: fek, iv: iv)
        let sealed = Data(repeating: 0xAB, count: 256)   // stand-in sealed FEK

        let encoded = Bzff(origSize: UInt64(plaintext.count), iv: iv, sealedFEK: sealed, cipher: cipher).encode()
        XCTAssertEqual(encoded.prefix(8), Data("bzff0001".utf8))

        let decoded = try Bzff.decode(encoded)
        XCTAssertEqual(decoded.origSize, UInt64(plaintext.count))
        XCTAssertEqual(decoded.iv, iv)
        XCTAssertEqual(decoded.sealedFEK, sealed)

        let back = try BZCrypto.aesDecrypt(decoded.cipher, key: fek, iv: iv)
        XCTAssertEqual(back, plaintext)
    }

    func testBzffTamperDetected() throws {
        var encoded = Bzff(origSize: 3, iv: BZCrypto.randomBytes(16),
                           sealedFEK: Data(repeating: 1, count: 256),
                           cipher: Data([1, 2, 3, 4, 5, 6, 7, 8])).encode()
        encoded[20] ^= 0xFF                                  // flip a byte
        XCTAssertThrowsError(try Bzff.decode(encoded))       // SHA-1 must catch it
    }

    func testBzcombRoundTrip() throws {
        let a = Bzff(origSize: 1, iv: BZCrypto.randomBytes(16), sealedFEK: Data(repeating: 2, count: 256),
                     cipher: Data([9, 9, 9, 9, 9, 9, 9, 9])).encode()
        let b = Bzff(origSize: 2, iv: BZCrypto.randomBytes(16), sealedFEK: Data(repeating: 3, count: 256),
                     cipher: Data([7, 7, 7, 7, 7, 7, 7, 7])).encode()
        let fg1 = Bzcomb.makeFguid(hostHex40: String(repeating: "a", count: 40), fileSha1Hex40: String(repeating: "b", count: 40))
        let fg2 = Bzcomb.makeFguid(hostHex40: String(repeating: "a", count: 40), fileSha1Hex40: String(repeating: "c", count: 40))

        let comb = Bzcomb(entries: [.init(fguid: fg1, bzff: a), .init(fguid: fg2, bzff: b)]).encode()
        XCTAssertEqual(comb.prefix(16), Data("bz_many_files_2\n".utf8))

        let decoded = try Bzcomb.decode(comb)
        XCTAssertEqual(decoded.entries.count, 2)
        XCTAssertEqual(decoded.entries[0].fguid, fg1)
        XCTAssertEqual(decoded.entries[0].bzff, a)
        XCTAssertEqual(decoded.entries[1].bzff, b)
    }

    func testFguidIs83Chars() {
        let fg = Bzcomb.makeFguid(hostHex40: String(repeating: "a", count: 40),
                                  fileSha1Hex40: String(repeating: "b", count: 40))
        XCTAssertEqual(fg.count, 83)
    }
}
