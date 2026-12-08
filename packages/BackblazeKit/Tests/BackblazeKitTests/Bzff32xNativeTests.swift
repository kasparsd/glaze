import Foundation
import Security
import XCTest
import zlib
@testable import BackblazeKit

final class Bzff32xNativeTests: XCTestCase {
    func testNativePayloadWithGeneratedRegistrationKey() throws {
        let keys = try BZCrypto.generateRSAKeyPair()
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: dir) }
        let keyURL = dir.appendingPathComponent("pek_private.der")
        try BZCrypto.savePrivateKey(keys.priv, to: keyURL)
        let savedPrivateKey = try BZCrypto.loadPrivateKey(from: keyURL)
        let publicKey = try XCTUnwrap(SecKeyCopyPublicKey(savedPrivateKey))

        let innerRecord = Data(repeating: 0x7d, count: 70_000) + Data([0, 0xff, 0x71])
        for expected in [Data(), innerRecord] {
            let payload = try Bzff32xNative.encodePayload(innerRecord: expected, publicKey: publicKey)
            let hguid = "0123456789abcdef01234567"
            let entry = try LiveWire.buildBzffChunk(typeDigit: 0, hguid: hguid, fileId: 7,
                                                     timestamp: "20261208201110", payload: payload)
            let decoded = try LiveWire.decodeBzffChunk(entry.chunk)
            XCTAssertEqual(decoded.payload, payload)
            XCTAssertEqual(entry.chunk.prefix(80), Data("bzff320_\(hguid)000000000000000720261208201110000000-------_n___".utf8))
            XCTAssertEqual(entry.chunk.suffix(10).prefix(6), Data("qbzend".utf8))

            let trailer = entry.chunk.dropLast(4).withUnsafeBytes { bytes in
                (~UInt32(crc32(0, bytes.bindMemory(to: Bytef.self).baseAddress, uInt(bytes.count)))).littleEndian
            }
            XCTAssertEqual(entry.chunk.suffix(4), withUnsafeBytes(of: trailer) { Data($0) })
            XCTAssertEqual(entry.contentSha1, BZCrypto.sha1(entry.chunk))

            let envelope = payload.prefix(256)
            let ciphertext = payload.dropFirst(256).dropLast()
            XCTAssertFalse(ciphertext.isEmpty)
            XCTAssertEqual(ciphertext.count % 16, 0)
            var error: Unmanaged<CFError>?
            let keyAndIV = try XCTUnwrap(SecKeyCreateDecryptedData(keys.priv, .rsaEncryptionPKCS1,
                                                                  envelope as CFData, &error) as Data?,
                                         error?.takeRetainedValue().localizedDescription ?? "")
            guard keyAndIV.count == 32 else {
                XCTFail("expected the RSA envelope to contain a 16-byte key and 16-byte IV")
                return
            }
            let compressed = try BZCrypto.aesDecrypt(Data(ciphertext), key: keyAndIV.prefix(16), iv: keyAndIV.suffix(16))
            var consumed = uLong(compressed.count)
            var outputSize = uLong(max(1, expected.count))
            var inflated = Data(count: Int(outputSize))
            let status = inflated.withUnsafeMutableBytes { output in
                compressed.withUnsafeBytes { input in
                    uncompress2(output.bindMemory(to: Bytef.self).baseAddress, &outputSize,
                                input.bindMemory(to: Bytef.self).baseAddress, &consumed)
                }
            }
            XCTAssertEqual(status, Z_OK)
            XCTAssertEqual(consumed, uLong(compressed.count))
            XCTAssertEqual(inflated.prefix(Int(outputSize)), expected)
        }
    }

    func testRejectsPrivateAndWrongSizeKeys() throws {
        let keys = try BZCrypto.generateRSAKeyPair()
        let wrongSize = try BZCrypto.generateRSAKeyPair(bits: 1024)
        XCTAssertThrowsError(try Bzff32xNative.encodePayload(innerRecord: Data(), publicKey: keys.priv))
        XCTAssertThrowsError(try Bzff32xNative.encodePayload(innerRecord: Data(), publicKey: wrongSize.pub))
    }
}
