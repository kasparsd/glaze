import Foundation

/// bzcomb ("bz_many_files_2") — a batch of bzff objects, matching the Node codec.
///
///   magic 16 "bz_many_files_2\n" | count u32
///   | repeated: fguid[83 ascii, space-padded] + len u64 + bzff
///   | sha1(20) over the body
public struct Bzcomb {
    public static let magic = "bz_many_files_2\n"
    public static let fguidLen = 83

    public struct Entry { public let fguid: String; public let bzff: Data
        public init(fguid: String, bzff: Data) { self.fguid = fguid; self.bzff = bzff } }

    public let entries: [Entry]
    public init(entries: [Entry]) { self.entries = entries }

    public func encode() -> Data {
        var w = ByteWriter()
        w.appendASCII(Bzcomb.magic)
        w.u32(UInt32(entries.count))
        for e in entries {
            var fg = Data(e.fguid.prefix(Bzcomb.fguidLen).utf8)
            if fg.count < Bzcomb.fguidLen { fg.append(Data(repeating: 0x20, count: Bzcomb.fguidLen - fg.count)) }
            w.append(fg)
            w.u64(UInt64(e.bzff.count))
            w.append(e.bzff)
        }
        var body = w.data
        body.append(BZCrypto.sha1(body))
        return body
    }

    public static func decode(_ buf: Data) throws -> Bzcomb {
        let magicData = Data(magic.utf8)
        guard buf.count >= magicData.count + 4 + 20,
              buf.prefix(magicData.count) == magicData else {
            throw BZError.format("bzcomb magic missing (expected bz_many_files_2)")
        }
        let body = buf.subdata(in: buf.startIndex..<(buf.endIndex - 20))
        let sha = buf.subdata(in: (buf.endIndex - 20)..<buf.endIndex)
        guard BZCrypto.sha1(body) == sha else { throw BZError.format("bzcomb SHA-1 mismatch") }

        var r = ByteReader(buf)
        _ = try r.take(magicData.count)
        let count = try r.u32()
        var out: [Entry] = []
        for _ in 0..<count {
            let fgRaw = try r.take(fguidLen)
            let fguid = String(data: fgRaw, encoding: .ascii)?
                .trimmingCharacters(in: CharacterSet(charactersIn: " ")) ?? ""
            let len = Int(try r.u64())
            let bzff = try r.take(len)
            out.append(Entry(fguid: fguid, bzff: bzff))
        }
        return Bzcomb(entries: out)
    }

    /// 83-char fguid: "f" + 40-hex host id + 40-hex file sha1 + pad. Matches makeFguid().
    public static func makeFguid(hostHex40: String, fileSha1Hex40: String) -> String {
        let s = ("f" + hostHex40 + fileSha1Hex40 + "00").prefix(fguidLen)
        return s.padding(toLength: fguidLen, withPad: "0", startingAt: 0)
    }
}
