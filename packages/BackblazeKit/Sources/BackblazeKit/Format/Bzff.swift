import Foundation

/// bzff v1 — one encrypted file object. Byte-for-byte identical to the Node
/// codec in `apps/emulator/src/lib/bzformat.ts`. See architecture map §4.
///
///   magic 8 "bzff0001" | flags u32 | origSize u64 | encSize u64
///   | ivLen u16 | iv | fekLen u16 | sealedFEK | cipher | sha1(20)
public struct Bzff {
    public static let magic = "bzff0001"

    public let origSize: UInt64
    public let iv: Data
    public let sealedFEK: Data
    public let cipher: Data
    public let encrypted: Bool

    public init(origSize: UInt64, iv: Data, sealedFEK: Data, cipher: Data, encrypted: Bool = true) {
        self.origSize = origSize; self.iv = iv; self.sealedFEK = sealedFEK
        self.cipher = cipher; self.encrypted = encrypted
    }

    public func encode() -> Data {
        var w = ByteWriter()
        w.appendASCII(Bzff.magic)                 // 8
        w.u32(encrypted ? 1 : 0)                  // flags
        w.u64(origSize)                           // origSize
        w.u64(UInt64(cipher.count))               // encSize
        w.u16(UInt16(iv.count))                    // ivLen
        w.append(iv)
        w.u16(UInt16(sealedFEK.count))             // fekLen
        w.append(sealedFEK)
        w.append(cipher)
        var body = w.data
        body.append(BZCrypto.sha1(body))           // trailing SHA-1 over everything above
        return body
    }

    public static func decode(_ buf: Data) throws -> Bzff {
        guard buf.count >= 8 + 4 + 8 + 8 + 2 + 20 else { throw BZError.format("bzff too small") }
        let body = buf.subdata(in: buf.startIndex..<(buf.endIndex - 20))
        let sha = buf.subdata(in: (buf.endIndex - 20)..<buf.endIndex)
        guard BZCrypto.sha1(body) == sha else { throw BZError.format("bzff SHA-1 mismatch") }

        var r = ByteReader(buf)
        let magic = try r.take(8)
        guard String(data: magic, encoding: .ascii) == Bzff.magic else { throw BZError.format("bad bzff magic") }
        let flags = try r.u32()
        let origSize = try r.u64()
        let encSize = try r.u64()
        let ivLen = Int(try r.u16())
        let iv = try r.take(ivLen)
        let fekLen = Int(try r.u16())
        let sealedFEK = try r.take(fekLen)
        let cipher = try r.take(Int(encSize))
        return Bzff(origSize: origSize, iv: iv, sealedFEK: sealedFEK, cipher: cipher, encrypted: (flags & 1) == 1)
    }

    /// SHA-1 of the whole encoded object — what bz_done references as resultBzffSHA1.
    public static func objectSha1Hex(_ encoded: Data) -> String { BZCrypto.sha1Hex(encoded) }
}
