import Foundation

/// Wire helpers for the PRODUCTION personal-backup flow, as captured from the genuine
/// client (10.0.4.1081) — see docs/protocol/capture-log.md. Pure Foundation (no Security/CommonCrypto)
/// so it is testable anywhere. Mirrors packages/protocol-ts/src/production.ts.
///
/// CONFIRMED = observed on the wire. ASSUMED = the capture is redacted/silent there.
public enum LiveWire {

    public static let clientVersion = "10.0.4.1081"                       // CONFIRMED (win build captured)
    public static let userAgentInstaller = "BackblazeInstaller/\(clientVersion)" // auth + registration
    public static let userAgentAgent = "backblaze_agent/\(clientVersion)"         // service + uploads
    public static let manyFilesMagic = "bz_many_files_2"

    // MARK: identifiers

    /// Client-generated host GUID: 24 lowercase hex (CONFIRMED — not server-minted).
    public static func generateHguid() -> String {
        (0..<12).map { _ in String(format: "%02x", UInt8.random(in: 0...255)) }.joined()
    }

    /// nqhost = "<12hex machine-id>_<YYYY>_<MM>_<DD>" (UTC). Sent hex-encoded as nqhostHex.
    public static func nqhost(machineId12: String, date: Date = Date()) -> String {
        let c = utc.dateComponents([.year, .month, .day], from: date)
        return String(format: "%@_%04d_%02d_%02d", machineId12, c.year!, c.month!, c.day!)
    }

    public static func hexASCII(_ s: String) -> String {
        s.utf8.map { String(format: "%02x", $0) }.joined()
    }

    /// bzsanity = sha1(hex(email)) hex chars at [1,3,5,7] — needs a SHA-1, so callers pass one in.
    public static func bzsanity(email: String, sha1Hex: (Data) -> String) -> String {
        let h = Array(sha1Hex(Data(hexASCII(email).utf8)))
        return String([h[1], h[3], h[5], h[7]])
    }

    /// "c000_v0001418_t0012" → (cluster "000", vault "0001418", target "0012").
    public static func parseCvt(_ cvt: String) throws -> (cluster: String, vault: String, target: String) {
        let parts = cvt.split(separator: "_")
        guard parts.count == 3, parts[0].hasPrefix("c"), parts[1].hasPrefix("v"), parts[2].hasPrefix("t") else {
            throw BZError.format("bad cvt: \(cvt)")
        }
        return (String(parts[0].dropFirst()), String(parts[1].dropFirst()), String(parts[2].dropFirst()))
    }

    /// The real 83-char fguid (CONFIRMED layout):
    ///   4_h<24hex hguid>_f<16hex fileid>_d<YYYYMMDD>_m<HHMMSS>_c<cluster>_v<vault>_t<target>
    /// The batch header uses fileid 0. It carries NO content SHA-1 (unlike the emulator's
    /// stand-in `Bzcomb.makeFguid`); dedup is a separate `filecheck` call.
    public static func fguid(hguid: String, fileId: UInt64 = 0, cvt: String, date: Date = Date()) throws -> String {
        guard hguid.count == 24, hguid.allSatisfy({ $0.isHexDigit && !$0.isUppercase }) else {
            throw BZError.format("hguid must be 24 lowercase hex")
        }
        let (c, v, t) = try parseCvt(cvt)
        let d = utc.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
        let fid = String(fileId, radix: 16).leftPadded(to: 16)
        let s = "4_h\(hguid)_f\(fid)_d" + String(format: "%04d%02d%02d", d.year!, d.month!, d.day!)
            + "_m" + String(format: "%02d%02d%02d", d.hour!, d.minute!, d.second!)
            + "_c\(c)_v\(v)_t\(t)"
        guard s.count == 83 else { throw BZError.format("fguid length \(s.count) != 83 (cvt \(cvt))") }
        return s
    }

    // MARK: upload_batch_of_files body  (byte-exact port of packages/protocol-ts/src/bzmany2.ts)
    //
    // The TS codec was validated against the real captured 563829-byte batch (decode→encode
    // reproduces it byte-for-byte). This is the same format; the two implementations emit
    // identical bytes.
    //
    //   "bz_many_files_2"                     15  ASCII magic
    //   "0"                                    1  constant lead byte
    //   <fguid>                               83  ASCII (LiveWire.fguid)
    //   <count>                                4  ASCII hex — number of chunks
    //   <totalSize>                            8  ASCII hex — full batch length
    //   index[count] × 44:  <fileId>16 hex  <chunkLen>8 hex  <contentSha1>20 raw
    //   <indexSha1>                           20  raw — SHA-1( bytes[0 .. end of index] )
    //   chunk[count] (chunkLen bytes each): a bzff32x container (see BzffChunk)
    //
    // contentSha1 is the SHA-1 of the WHOLE chunk bytes (header+payload+bzend+trailer); the
    // pod validates it. Build chunks with buildBzffChunk, which computes it and the JAMCRC trailer.

    public static let manyFilesLead = "0"
    public static let mfFguidLen = 83
    public static let mfIndexEntry = 44
    public static let mfBzffHeader = 80
    static let bzend = "bzend"

    /// A bzff32x per-file chunk: 80-byte ASCII header + payload + "bzend" + 4-byte trailer.
    /// typeDigit = batch lead-entry marker: 0 for the FIRST chunk of a batch, 1 for every
    /// following chunk (CONFIRMED from the capture; it does not mean small vs large file).
    /// flags default "000000-------_n___".
    public struct BzffChunk: Sendable {
        public let typeDigit: Int           // 0 = batch lead entry, 1 = rest
        public let hguid: String            // 24 hex
        public let fileId: UInt64           // 16 hex
        public let timestamp: String        // 14 chars YYYYMMDDHHMMSS
        public let flags: String
        public let payload: Data            // flag + IV + AES-CBC ciphertext (+ 0x71 on upload)
        public let trailer: Data            // 4 bytes: JAMCRC (LE) over header..bzend
        public init(typeDigit: Int, hguid: String, fileId: UInt64, timestamp: String,
                    flags: String = "000000-------_n___", payload: Data, trailer: Data) {
            self.typeDigit = typeDigit; self.hguid = hguid; self.fileId = fileId
            self.timestamp = timestamp; self.flags = flags; self.payload = payload; self.trailer = trailer
        }
    }

    /// One batch entry: the chunk's fileId, the whole-chunk SHA-1, and the full bzff32x chunk bytes.
    public struct Bzmany2Entry: Sendable {
        public let fileId: UInt64
        public let contentSha1: Data        // 20 bytes — SHA-1 of the whole chunk
        public let chunk: Data              // full bzff32x chunk bytes
        public init(fileId: UInt64, contentSha1: Data, chunk: Data) {
            self.fileId = fileId; self.contentSha1 = contentSha1; self.chunk = chunk
        }
    }

    public struct DecodedBzmany2: Sendable {
        public let fguid: String
        public let totalSize: Int
        public let indexSha1Valid: Bool
        public let entries: [Bzmany2Entry]
    }

    private static func hx(_ n: UInt64, _ width: Int) -> String { String(n, radix: 16).leftPadded(to: width) }

    public static func encodeBzffChunk(_ c: BzffChunk) throws -> Data {
        guard c.hguid.count == 24 else { throw BZError.format("hguid must be 24 hex") }
        guard c.timestamp.count == 14 else { throw BZError.format("timestamp must be 14 chars") }
        guard c.trailer.count == 4 else { throw BZError.format("trailer must be 4 bytes") }
        let header = "bzff32\(c.typeDigit)_\(c.hguid)\(hx(c.fileId, 16))\(c.timestamp)\(c.flags)"
        guard header.count == mfBzffHeader else { throw BZError.format("bzff header must be \(mfBzffHeader) bytes, got \(header.count)") }
        var out = Data(header.utf8)
        out.append(c.payload)
        out.append(Data(bzend.utf8))
        out.append(c.trailer)
        return out
    }

    /// Strict decoder: never traps on hostile input; validates every header field.
    public static func decodeBzffChunk(_ buf: Data) throws -> BzffChunk {
        let b = [UInt8](buf)
        guard b.count >= mfBzffHeader + 9 else { throw BZError.format("bzff chunk too short") }
        // bzend sits exactly 9 bytes from the end (5 "bzend" + 4 trailer)
        guard Array(b[(b.count - 9)..<(b.count - 4)]) == Array(bzend.utf8) else {
            throw BZError.format("bzff chunk missing bzend/trailer")
        }
        let h = Array(b[0..<mfBzffHeader])
        guard h.allSatisfy({ $0 >= 0x20 && $0 < 0x7f }) else { throw BZError.format("bzff header is not ASCII") }
        func field(_ lo: Int, _ hi: Int) -> String { String(decoding: h[lo..<hi], as: UTF8.self) }
        guard field(0, 6) == "bzff32", h[7] == UInt8(ascii: "_") else { throw BZError.format("bad bzff32x header") }
        guard h[6] == UInt8(ascii: "0") || h[6] == UInt8(ascii: "1") else { throw BZError.format("bad bzff type digit") }
        let hguid = field(8, 32)
        guard hguid.allSatisfy({ $0.isHexDigit && !$0.isUppercase }) else { throw BZError.format("bad bzff hguid") }
        guard let fileId = UInt64(field(32, 48), radix: 16) else { throw BZError.format("bad bzff fileId") }
        let timestamp = field(48, 62)
        guard timestamp.allSatisfy(\.isASCIIDigitChar) else { throw BZError.format("bad bzff timestamp") }
        return BzffChunk(typeDigit: Int(h[6] - UInt8(ascii: "0")), hguid: hguid, fileId: fileId,
                         timestamp: timestamp, flags: field(62, 80),
                         payload: Data(b[mfBzffHeader..<(b.count - 9)]), trailer: Data(b[(b.count - 4)...]))
    }

    public static func encodeBzmany2(fguid: String, entries: [Bzmany2Entry]) throws -> Data {
        guard fguid.count == mfFguidLen else { throw BZError.format("fguid must be \(mfFguidLen) chars") }
        for e in entries where e.contentSha1.count != 20 { throw BZError.format("contentSha1 must be 20 bytes") }

        var head = Data(manyFilesMagic.utf8)                 // 15
        head.append(Data(manyFilesLead.utf8))               // +1
        head.append(Data(fguid.utf8))                        // +83  → 99
        let count = Data(hx(UInt64(entries.count), 4).utf8)  // 4

        var index = Data()
        for e in entries {
            index.append(Data((hx(e.fileId, 16) + hx(UInt64(e.chunk.count), 8)).utf8))
            index.append(e.contentSha1)
        }
        let sumChunks = entries.reduce(0) { $0 + $1.chunk.count }
        let totalSize = head.count + count.count + 8 + index.count + 20 + sumChunks
        let sizeField = Data(hx(UInt64(totalSize), 8).utf8)

        var upToIndex = head; upToIndex.append(count); upToIndex.append(sizeField); upToIndex.append(index)
        var out = upToIndex
        out.append(sha1(upToIndex))
        for e in entries { out.append(e.chunk) }
        return out
    }

    /// The payload flag byte seen in genuine-client chunks (0x7d/0x77/0x86 all observed;
    /// the pod does not validate it). payload = flag + IV(16) + AES-128-CBC ciphertext.
    public static let bzffFlag: UInt8 = 0x7d

    /// The pod's only payload check: the last payload byte must be 0x71 (CONFIRMED by
    /// black-box probing — docs/protocol/spec.md). Upload payloads are
    /// `flag + IV + ciphertext + 0x71`; without it the batch is refused.
    public static let bzffPayloadTerminator: UInt8 = 0x71

    /// CRC-32/JAMCRC = ~crc32: standard reflected CRC-32 (poly 0xedb88320, init 0xffffffff)
    /// WITHOUT the final inversion. The 4-byte bzff trailer is this over header..bzend, LE.
    public static func jamcrc32(_ data: Data) -> UInt32 {
        var crc: UInt32 = 0xffff_ffff
        for byte in data {
            crc ^= UInt32(byte)
            for _ in 0..<8 { crc = (crc >> 1) ^ (0xedb8_8320 & (0 &- (crc & 1))) }
        }
        return crc   // jamcrc omits the usual `^ 0xffffffff`
    }

    /// true if the chunk's last 4 bytes (LE) equal jamcrc32 over everything before them.
    public static func verifyBzffTrailer(_ buf: Data) -> Bool {
        let b = [UInt8](buf); let n = b.count
        guard n >= 4 else { return false }
        let want = UInt32(b[n - 4]) | (UInt32(b[n - 3]) << 8) | (UInt32(b[n - 2]) << 16) | (UInt32(b[n - 1]) << 24)
        return jamcrc32(Data(b[0..<(n - 4)])) == want
    }

    /// Given a bzff32x header + payload (payload must be `0x7d + IV + AES-CBC`, length ≡ 1 mod 16),
    /// produce the full chunk with its JAMCRC trailer, and the index entry whose contentSha1 is
    /// SHA-1 of the WHOLE chunk (header+payload+bzend+trailer) — the server validates that.
    public static func buildBzffChunk(typeDigit: Int, hguid: String, fileId: UInt64, timestamp: String,
                                      flags: String = "000000-------_n___", payload: Data) throws -> Bzmany2Entry {
        guard hguid.count == 24 else { throw BZError.format("hguid must be 24 hex") }
        guard timestamp.count == 14 else { throw BZError.format("timestamp must be 14 chars") }
        let header = "bzff32\(typeDigit)_\(hguid)\(hx(fileId, 16))\(timestamp)\(flags)"
        guard header.count == mfBzffHeader else { throw BZError.format("bzff header must be \(mfBzffHeader) bytes, got \(header.count)") }
        var preTrailer = Data(header.utf8); preTrailer.append(payload); preTrailer.append(Data(bzend.utf8))
        let crc = jamcrc32(preTrailer)
        var chunk = preTrailer
        chunk.append(contentsOf: [UInt8(crc & 0xff), UInt8((crc >> 8) & 0xff), UInt8((crc >> 16) & 0xff), UInt8((crc >> 24) & 0xff)])
        return Bzmany2Entry(fileId: fileId, contentSha1: sha1(chunk), chunk: chunk)
    }

    // --- Large-file chunking (measured from the capture; docs/protocol/capture-log.md §4) ---
    public static let aesBlock = 16
    /// Standard large-file chunk: 3882 AES-128-CBC blocks of ciphertext (62112 bytes).
    public static let stdChunkCiphertext = 3882 * 16
    /// Per-chunk bzff overhead: 80-byte header + 1 flag byte + "bzend"(5) + trailer(4).
    public static let chunkOverhead = 80 + 1 + 5 + 4

    /// Prepend the 1-byte flag to the body. The real payload is `0x7d + IV(16) + AES-CBC`
    /// (no per-chunk sealed FEK — the key is Backblaze-escrowed), so pass IV+ciphertext as `ciphertext`.
    public static func framePayload(flag: UInt8, ciphertext: Data) throws -> Data {
        guard ciphertext.count % aesBlock == 0 else { throw BZError.format("ciphertext must be a multiple of 16") }
        var out = Data([flag]); out.append(ciphertext); return out
    }

    /// What an upload must carry: `framePayload` + the 0x71 terminator the pod checks.
    public static func frameUploadPayload(flag: UInt8 = bzffFlag, ivAndCiphertext: Data) throws -> Data {
        var out = try framePayload(flag: flag, ciphertext: ivAndCiphertext)
        out.append(bzffPayloadTerminator)
        return out
    }

    public static func payloadIsTerminated(_ payload: Data) -> Bool { payload.last == bzffPayloadTerminator }

    /// Plaintext length of each chunk for a large file. Reassembly is by fileId order
    /// (the bzff header carries no offset/index). Default chunk ≈ the observed 62112-ct chunk.
    public static func planChunks(plaintextSize: Int, chunkPlaintext: Int = (3882 * 16) - 16) -> [Int] {
        if plaintextSize <= chunkPlaintext { return [plaintextSize] }
        var out: [Int] = []
        var off = 0
        while off < plaintextSize { out.append(min(chunkPlaintext, plaintextSize - off)); off += chunkPlaintext }
        return out
    }

    /// Strict decoder: bounds-checks every field, requires totalSize == buffer length, rejects
    /// a hostile count before allocating, and rejects trailing bytes. Never traps.
    public static func decodeBzmany2(_ buf: Data) throws -> DecodedBzmany2 {
        let b = [UInt8](buf)
        let fixed = manyFilesMagic.count + 1 + mfFguidLen + 4 + 8           // 111
        func ascii(_ lo: Int, _ hi: Int) -> String { String(decoding: b[lo..<hi], as: UTF8.self) }
        func hex(_ lo: Int, _ hi: Int, _ what: String) throws -> UInt64 {
            let raw = b[lo..<hi]
            guard raw.allSatisfy({ ($0 >= 0x30 && $0 <= 0x39) || ($0 >= 0x61 && $0 <= 0x66) || ($0 >= 0x41 && $0 <= 0x46) }),
                  let v = UInt64(String(decoding: raw, as: UTF8.self), radix: 16) else {
                throw BZError.format("bad \(what)")
            }
            return v
        }
        guard b.count >= fixed, ascii(0, manyFilesMagic.count) == manyFilesMagic else {
            throw BZError.format("bad bz_many_files_2 magic")
        }
        guard b[15] == UInt8(ascii: "0") else { throw BZError.format("bad bz_many_files_2 lead byte") }
        var p = 16
        let fguid = ascii(p, p + mfFguidLen); p += mfFguidLen
        let count = Int(try hex(p, p + 4, "count")); p += 4
        let totalSize = Int(try hex(p, p + 8, "totalSize")); p += 8
        guard totalSize == b.count else { throw BZError.format("totalSize \(totalSize) != buffer \(b.count)") }
        guard count <= (b.count - p - 20) / mfIndexEntry else { throw BZError.format("count \(count) exceeds buffer") }

        var index: [(fileId: UInt64, len: Int, sha: Data)] = []
        index.reserveCapacity(count)
        for _ in 0..<count {
            let fileId = try hex(p, p + 16, "fileId")
            let len = Int(try hex(p + 16, p + 24, "chunk length"))
            index.append((fileId, len, Data(b[(p + 24)..<(p + 44)]))); p += mfIndexEntry
        }
        let indexSha1Valid = sha1(Data(b[0..<p])) == Data(b[p..<(p + 20)]); p += 20

        var entries: [Bzmany2Entry] = []
        entries.reserveCapacity(count)
        for e in index {
            guard e.len <= b.count - p else { throw BZError.format("chunk overruns buffer") }
            entries.append(Bzmany2Entry(fileId: e.fileId, contentSha1: e.sha, chunk: Data(b[p..<(p + e.len)]))); p += e.len
        }
        guard p == b.count else { throw BZError.format("\(b.count - p) trailing bytes after last chunk") }
        return DecodedBzmany2(fguid: fguid, totalSize: totalSize, indexSha1Valid: indexSha1Valid, entries: entries)
    }

    // MARK: SHA-1 (self-contained, so LiveWire needs no CommonCrypto/CryptoKit and builds anywhere)

    public static func sha1(_ data: Data) -> Data {
        var h0: UInt32 = 0x6745_2301, h1: UInt32 = 0xEFCD_AB89, h2: UInt32 = 0x98BA_DCFE
        var h3: UInt32 = 0x1032_5476, h4: UInt32 = 0xC3D2_E1F0
        var msg = [UInt8](data)
        let ml = UInt64(msg.count) &* 8
        msg.append(0x80)
        while msg.count % 64 != 56 { msg.append(0) }
        for i in (0..<8).reversed() { msg.append(UInt8((ml >> (UInt64(i) * 8)) & 0xff)) }

        func rol(_ v: UInt32, _ n: UInt32) -> UInt32 { (v << n) | (v >> (32 - n)) }
        for chunk in stride(from: 0, to: msg.count, by: 64) {
            var w = [UInt32](repeating: 0, count: 80)
            for i in 0..<16 {
                let j = chunk + i * 4
                w[i] = (UInt32(msg[j]) << 24) | (UInt32(msg[j + 1]) << 16) | (UInt32(msg[j + 2]) << 8) | UInt32(msg[j + 3])
            }
            for i in 16..<80 { w[i] = rol(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1) }
            var a = h0, b2 = h1, c = h2, d = h3, e = h4
            for i in 0..<80 {
                let (f, k): (UInt32, UInt32)
                switch i {
                case 0..<20:  (f, k) = ((b2 & c) | (~b2 & d), 0x5A82_7999)
                case 20..<40: (f, k) = (b2 ^ c ^ d, 0x6ED9_EBA1)
                case 40..<60: (f, k) = ((b2 & c) | (b2 & d) | (c & d), 0x8F1B_BCDC)
                default:      (f, k) = (b2 ^ c ^ d, 0xCA62_C1D6)
                }
                let t = rol(a, 5) &+ f &+ e &+ k &+ w[i]
                e = d; d = c; c = rol(b2, 30); b2 = a; a = t
            }
            h0 = h0 &+ a; h1 = h1 &+ b2; h2 = h2 &+ c; h3 = h3 &+ d; h4 = h4 &+ e
        }
        var out = Data(capacity: 20)
        for v in [h0, h1, h2, h3, h4] { for s in [24, 16, 8, 0] { out.append(UInt8((v >> UInt32(s)) & 0xff)) } }
        return out
    }

    // MARK: CA XML replies

    /// Attributes of the first `<response …/>` (or named) element, e.g. sync_host_info's
    /// `bz_auth_token`, `bz_upload_url`, `bz_cvt`, or an upload's `result="true"`.
    public static func xmlAttributes(_ xml: String, element: String = "response") -> [String: String] {
        guard let start = xml.range(of: "<\(element)"),
              let end = xml.range(of: ">", range: start.upperBound..<xml.endIndex) else { return [:] }
        let body = xml[start.upperBound..<end.lowerBound]
        var out = [String: String]()
        var rest = Substring(body)
        while let eq = rest.firstIndex(of: "=") {
            let key = rest[..<eq].trimmingCharacters(in: .whitespacesAndNewlines)
            let afterEq = rest[rest.index(after: eq)...].drop(while: { $0 == " " })
            guard afterEq.first == "\"" else { break }
            let valStart = afterEq.index(after: afterEq.startIndex)
            guard let valEnd = afterEq[valStart...].firstIndex(of: "\"") else { break }
            if !key.isEmpty { out[key] = String(afterEq[valStart..<valEnd]) }
            rest = afterEq[afterEq.index(after: valEnd)...]
        }
        return out
    }

    // MARK: multipart/form-data (control-plane POSTs to caNNN are multipart — CONFIRMED)

    public static func multipart(fields: [(String, String)],
                                 files: [(name: String, filename: String, data: Data)] = []) -> (body: Data, contentType: String) {
        let boundary = "------------------------" + generateHguid().prefix(16)
        var body = Data()
        for (k, v) in fields {
            body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(k)\"\r\n\r\n\(v)\r\n".utf8))
        }
        for f in files {
            body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(f.name)\"; filename=\"\(f.filename)\"\r\nContent-Type: application/octet-stream\r\n\r\n".utf8))
            body.append(f.data)
            body.append(Data("\r\n".utf8))
        }
        body.append(Data("--\(boundary)--\r\n".utf8))
        return (body, "multipart/form-data; boundary=\(boundary)")
    }

    private static let utc: Calendar = {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = TimeZone(identifier: "UTC")!
        return c
    }()
}

extension Character {
    var isASCIIDigitChar: Bool { isASCII && isNumber }
}

extension String {
    func leftPadded(to n: Int, with ch: Character = "0") -> String {
        count >= n ? self : String(repeating: ch, count: n - count) + self
    }
}
