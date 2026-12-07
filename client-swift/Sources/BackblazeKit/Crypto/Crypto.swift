import Foundation
import CommonCrypto
import CryptoKit
import Security

/// The three primitives Backblaze uses for its end-to-end backup encryption
/// (architecture map §4):
///   • per-file AES-128-CBC with a random File Encryption Key (FEK)
///   • the FEK RSA-2048-sealed to the account's public key (PEK)
///   • SHA-1 integrity over the bzff object
public enum BZCrypto {

    // MARK: SHA-1

    public static func sha1(_ data: Data) -> Data {
        Data(Insecure.SHA1.hash(data: data))
    }

    public static func sha1Hex(_ data: Data) -> String {
        sha1(data).map { String(format: "%02x", $0) }.joined()
    }

    // MARK: AES-128-CBC (PKCS7)  — matches node `aes-128-cbc`

    public struct AESResult { public let iv: Data; public let ciphertext: Data }

    /// Encrypt with a fresh random 16-byte FEK + IV.
    public static func aesEncrypt(_ plaintext: Data, key: Data, iv: Data) throws -> Data {
        try crypt(plaintext, key: key, iv: iv, operation: CCOperation(kCCEncrypt))
    }

    public static func aesDecrypt(_ ciphertext: Data, key: Data, iv: Data) throws -> Data {
        try crypt(ciphertext, key: key, iv: iv, operation: CCOperation(kCCDecrypt))
    }

    public static func randomBytes(_ n: Int) -> Data {
        var d = Data(count: n)
        _ = d.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, n, $0.baseAddress!) }
        return d
    }

    private static func crypt(_ input: Data, key: Data, iv: Data, operation: CCOperation) throws -> Data {
        precondition(key.count == kCCKeySizeAES128, "FEK must be 16 bytes (AES-128)")
        precondition(iv.count == kCCBlockSizeAES128, "IV must be 16 bytes")
        var out = Data(count: input.count + kCCBlockSizeAES128)
        var moved = 0
        let status = out.withUnsafeMutableBytes { outP in
            input.withUnsafeBytes { inP in
                key.withUnsafeBytes { keyP in
                    iv.withUnsafeBytes { ivP in
                        CCCrypt(operation,
                                CCAlgorithm(kCCAlgorithmAES),
                                CCOptions(kCCOptionPKCS7Padding),
                                keyP.baseAddress, key.count,
                                ivP.baseAddress,
                                inP.baseAddress, input.count,
                                outP.baseAddress, out.count,
                                &moved)
                    }
                }
            }
        }
        guard status == kCCSuccess else { throw BZError.crypto("CCCrypt failed: \(status)") }
        out.removeSubrange(moved..<out.count)
        return out
    }

    // MARK: RSA-2048 keypair + OAEP(SHA-1) sealing  — matches node RSA_PKCS1_OAEP_PADDING + oaepHash sha1

    public struct KeyPair {
        public let priv: SecKey
        public let pub: SecKey
    }

    public static func generateRSAKeyPair(bits: Int = 2048) throws -> KeyPair {
        let attrs: [String: Any] = [
            kSecAttrKeyType as String: kSecAttrKeyTypeRSA,
            kSecAttrKeySizeInBits as String: bits
        ]
        var error: Unmanaged<CFError>?
        guard let priv = SecKeyCreateRandomKey(attrs as CFDictionary, &error),
              let pub = SecKeyCopyPublicKey(priv) else {
            throw BZError.crypto("RSA keygen failed: \(error?.takeRetainedValue().localizedDescription ?? "?")")
        }
        return KeyPair(priv: priv, pub: pub)
    }

    /// Seal (encrypt) the 16-byte FEK to the public key → 256 bytes for RSA-2048.
    public static func sealFEK(_ fek: Data, with pub: SecKey) throws -> Data {
        var error: Unmanaged<CFError>?
        guard let sealed = SecKeyCreateEncryptedData(pub, .rsaEncryptionOAEPSHA1, fek as CFData, &error) as Data? else {
            throw BZError.crypto("sealFEK failed: \(error?.takeRetainedValue().localizedDescription ?? "?")")
        }
        return sealed
    }

    /// Unseal the FEK with the private key (used on restore).
    public static func unsealFEK(_ sealed: Data, with priv: SecKey) throws -> Data {
        var error: Unmanaged<CFError>?
        guard let fek = SecKeyCreateDecryptedData(priv, .rsaEncryptionOAEPSHA1, sealed as CFData, &error) as Data? else {
            throw BZError.crypto("unsealFEK failed: \(error?.takeRetainedValue().localizedDescription ?? "?")")
        }
        return fek
    }

    /// Export a public key as PEM for /api/set_pek. The emulator stores it opaquely;
    /// the real DC expects a specific encoding — confirm it during dynamic capture.
    public static func exportPublicKeyPEM(_ pub: SecKey) throws -> String {
        var error: Unmanaged<CFError>?
        guard let der = SecKeyCopyExternalRepresentation(pub, &error) as Data? else {
            throw BZError.crypto("export pubkey failed")
        }
        let b64 = der.base64EncodedString(options: [.lineLength64Characters, .endLineWithLineFeed])
        return "-----BEGIN RSA PUBLIC KEY-----\n\(b64)\n-----END RSA PUBLIC KEY-----\n"
    }

    /// Persist/load the private key (PEK) locally — it must never leave the machine.
    public static func savePrivateKey(_ priv: SecKey, to url: URL) throws {
        var error: Unmanaged<CFError>?
        guard let der = SecKeyCopyExternalRepresentation(priv, &error) as Data? else {
            throw BZError.crypto("export privkey failed")
        }
        try der.write(to: url, options: [.atomic, .completeFileProtection])
    }

    public static func loadPrivateKey(from url: URL, bits: Int = 2048) throws -> SecKey {
        let der = try Data(contentsOf: url)
        let attrs: [String: Any] = [
            kSecAttrKeyType as String: kSecAttrKeyTypeRSA,
            kSecAttrKeyClass as String: kSecAttrKeyClassPrivate,
            kSecAttrKeySizeInBits as String: bits
        ]
        var error: Unmanaged<CFError>?
        guard let key = SecKeyCreateWithData(der as CFData, attrs as CFDictionary, &error) else {
            throw BZError.crypto("load privkey failed")
        }
        return key
    }
}
