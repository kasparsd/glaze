import Foundation
import Security
import zlib

/// Default-account bzff32x envelope for caller-supplied inner record bytes.
public enum Bzff32xNative {
    /// Compress the inner record with zlib and seal it to the RSA-2048 registration
    /// public key. The returned payload includes the leading "q" of "qbzend"
    /// because LiveWire.buildBzffChunk appends the remaining five marker bytes.
    public static func encodePayload(innerRecord: Data, publicKey: SecKey) throws -> Data {
        let attributes = SecKeyCopyAttributes(publicKey) as? [String: Any]
        guard attributes?[kSecAttrKeySizeInBits as String] as? Int == 2048,
              attributes?[kSecAttrKeyClass as String] as? String == kSecAttrKeyClassPublic as String,
              SecKeyIsAlgorithmSupported(publicKey, .encrypt, .rsaEncryptionPKCS1) else {
            throw BZError.crypto("native bzff32x requires an RSA-2048 public key")
        }

        var keyAndIV = Data(count: 32)
        let randomStatus = keyAndIV.withUnsafeMutableBytes { bytes in
            SecRandomCopyBytes(kSecRandomDefault, bytes.count, bytes.baseAddress!)
        }
        guard randomStatus == errSecSuccess else {
            throw BZError.crypto("SecRandomCopyBytes failed: \(randomStatus)")
        }

        var rsaError: Unmanaged<CFError>?
        guard var payload = SecKeyCreateEncryptedData(publicKey, .rsaEncryptionPKCS1,
                                                       keyAndIV as CFData, &rsaError) as Data? else {
            let message = rsaError?.takeRetainedValue().localizedDescription ?? "unknown error"
            throw BZError.crypto("native bzff32x RSA envelope failed: \(message)")
        }
        let compressed = try compressZlib(innerRecord)
        payload.append(try BZCrypto.aesEncrypt(compressed, key: keyAndIV.prefix(16), iv: keyAndIV.suffix(16)))
        payload.append(LiveWire.bzffPayloadTerminator)
        return payload
    }

    private static func compressZlib(_ data: Data) throws -> Data {
        // compress2 emits the full RFC 1950 stream, including its Adler-32 trailer.
        // Apple's COMPRESSION_ZLIB emits raw RFC 1951 DEFLATE.
        var compressedSize = compressBound(uLong(data.count))
        var compressed = Data(count: Int(compressedSize))
        let status = compressed.withUnsafeMutableBytes { output in
            data.withUnsafeBytes { input in
                compress2(output.bindMemory(to: Bytef.self).baseAddress, &compressedSize,
                          input.bindMemory(to: Bytef.self).baseAddress, uLong(input.count),
                          Z_DEFAULT_COMPRESSION)
            }
        }
        guard status == Z_OK else { throw BZError.format("zlib compression failed: \(status)") }
        compressed.removeSubrange(Int(compressedSize)..<compressed.count)
        return compressed
    }
}
