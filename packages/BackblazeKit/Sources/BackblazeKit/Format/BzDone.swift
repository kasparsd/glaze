import Foundation

/// The `bz_done_YYYYMMDD_0.dat` version 5 line codec: port of `packages/protocol-ts/src/bzdone.ts`,
/// checked by `conformance/vectors/bzdone-v5.json`.
///
/// One line is 14 tab-separated columns (docs/protocol/spec.md §4, "bz_done v5"):
/// `5 | action | flags | timestamp | fguid | thread | fileId | chunkInfo | plaintextSha1 |
/// createTimeMs | modTimeMs | chunkFileRef | sizeBytes | path`.
/// The column order comes from public parsers; the filler for columns no source shows is ASSUMED.
public enum BzDone {
    public static let version = "5"
    public static let fieldCount = 14
    /// ASSUMED values, see the TypeScript codec for the reasoning.
    public static let flagsDefault = "---"
    /// REPORTED: real upload lines quoted by the client's author carry `u--`.
    public static let threadUpload = "u--"
    /// REPORTED fguid column of a `!` reassembly record: `r_h<hguid>` with dashes for fileId,
    /// date, time, vault and tome, keeping the cluster.
    public static func reassemblyFguid(hguid: String, cluster: String) -> String {
        "r_h\(hguid)_f\(String(repeating: "-", count: 16))_d\(String(repeating: "-", count: 8))_m\(String(repeating: "-", count: 6))_c\(cluster)_v\(String(repeating: "-", count: 7))_t\(String(repeating: "-", count: 4))"
    }
    public static let threadNone = "u--"
    public static let fguidNone = String(repeating: "-", count: 83)
    private static let sha1None = String(repeating: "-", count: 40)
    private static let timeNone = String(repeating: "-", count: 16)

    public enum Action: String { case added = "+", deduplicated = "=", deleted = "-", expired = "x", reassembled = "!" }

    public enum Chunk: Equatable {
        case whole, part(Int), reassembly(Int), none

        var text: String {
            switch self {
            case .whole: return "k0_n00000"
            case .part(let n): return "k5_n" + BzDone.hex(UInt64(n), 5)
            case .reassembly(let n): return "k1_n" + BzDone.hex(UInt64(n), 5)
            case .none: return "k-_n-----"
            }
        }

        static func parse(_ s: String) throws -> Chunk {
            if s == "k0_n00000" { return .whole }
            if s == "k-_n-----" { return .none }
            let digits = s.dropFirst(4)
            guard s.count == 9, digits.allSatisfy({ BzDone.isLowerHex($0) }), let n = Int(digits, radix: 16) else {
                throw BZError.format("bz_done: bad chunkInfo \(s)")
            }
            if s.hasPrefix("k5_n") { return .part(n) }
            if s.hasPrefix("k1_n") { return .reassembly(n) }
            throw BZError.format("bz_done: bad chunkInfo \(s)")
        }
    }

    public struct Line: Equatable {
        public var action: Action
        public var flags: String
        /// 14 digits, YYYYMMDDHHMMSS, UTC.
        public var timestamp: String
        public var fguid: String
        public var thread: String
        public var fileId: UInt64
        public var chunk: Chunk
        /// 40 lowercase hex, or nil for 40 dashes.
        public var sha1: String?
        public var createMs: UInt64?
        public var modMs: UInt64?
        public var chunkFileId: UInt64?
        public var size: UInt64
        public var path: String

        public init(action: Action, flags: String, timestamp: String, fguid: String, thread: String, fileId: UInt64,
                    chunk: Chunk, sha1: String?, createMs: UInt64?, modMs: UInt64?, chunkFileId: UInt64?,
                    size: UInt64, path: String) {
            self.action = action; self.flags = flags; self.timestamp = timestamp; self.fguid = fguid
            self.thread = thread; self.fileId = fileId; self.chunk = chunk; self.sha1 = sha1
            self.createMs = createMs; self.modMs = modMs; self.chunkFileId = chunkFileId
            self.size = size; self.path = path
        }

        /// Encode the line, without a trailing newline.
        public func encode() throws -> String {
            for (name, v) in [("flags", flags), ("fguid", fguid), ("thread", thread), ("path", path)]
            where v.contains(where: { $0 == "\t" || $0 == "\r" || $0 == "\n" }) {
                throw BZError.format("bz_done: \(name) has a tab or newline")
            }
            guard BzDone.isTimestamp(timestamp) else { throw BZError.format("bz_done: timestamp must be 14 digits") }
            if let h = sha1, !(h.count == 40 && h.allSatisfy({ BzDone.isLowerHex($0) })) {
                throw BZError.format("bz_done: sha1 must be 40 lowercase hex")
            }
            return [
                BzDone.version, action.rawValue, flags, timestamp, fguid, thread,
                BzDone.hex(fileId, 16), chunk.text, sha1 ?? BzDone.sha1None,
                createMs.map { BzDone.hex($0, 16) } ?? BzDone.timeNone,
                modMs.map { BzDone.hex($0, 16) } ?? BzDone.timeNone,
                chunkFileId.map { "cf" + BzDone.hex($0, 16) } ?? "-",
                String(size), path,
            ].joined(separator: "\t")
        }

        /// Parse one line (no trailing newline).
        public static func parse(_ line: String) throws -> Line {
            let f = line.components(separatedBy: "\t")
            guard f.count == BzDone.fieldCount else {
                throw BZError.format("bz_done: \(f.count) columns, want \(BzDone.fieldCount)")
            }
            guard f[0] == BzDone.version else { throw BZError.format("bz_done: version \(f[0]) is not 5") }
            guard let action = Action(rawValue: f[1]) else { throw BZError.format("bz_done: bad action \(f[1])") }
            guard BzDone.isTimestamp(f[3]) else { throw BZError.format("bz_done: timestamp must be 14 digits") }
            guard f[6].count == 16, f[6].allSatisfy({ BzDone.isLowerHex($0) }), let fileId = UInt64(f[6], radix: 16) else {
                throw BZError.format("bz_done: fileId must be 16 lowercase hex")
            }
            func optHex(_ s: String) throws -> UInt64? {
                if s.count == 16, s.allSatisfy({ $0 == "-" }) { return nil }
                guard s.count == 16, s.allSatisfy({ BzDone.isLowerHex($0) }), let v = UInt64(s, radix: 16) else {
                    throw BZError.format("bz_done: bad hex column \(s)")
                }
                return v
            }
            var sha1: String?
            if f[8] != BzDone.sha1None {
                guard f[8].count == 40, f[8].allSatisfy({ BzDone.isLowerHex($0) }) else {
                    throw BZError.format("bz_done: sha1 must be 40 lowercase hex")
                }
                sha1 = f[8]
            }
            var chunkFileId: UInt64?
            if f[11] != "-" {
                let id = f[11].dropFirst(2)
                guard f[11].hasPrefix("cf"), id.count == 16, id.allSatisfy({ BzDone.isLowerHex($0) }) else {
                    throw BZError.format("bz_done: bad chunkFileRef \(f[11])")
                }
                chunkFileId = UInt64(id, radix: 16)
            }
            guard !f[12].isEmpty, f[12].allSatisfy({ $0.isASCII && $0.isNumber }), let size = UInt64(f[12]) else {
                throw BZError.format("bz_done: size must be decimal")
            }
            return Line(action: action, flags: f[2], timestamp: f[3], fguid: f[4], thread: f[5], fileId: fileId,
                        chunk: try Chunk.parse(f[7]), sha1: sha1, createMs: try optHex(f[9]), modMs: try optHex(f[10]),
                        chunkFileId: chunkFileId, size: size, path: f[13])
        }
    }

    /// The daily file a line belongs in: `bz_done_YYYYMMDD_0.dat`, dated by its timestamp.
    public static func fileName(timestamp: String) -> String { "bz_done_\(timestamp.prefix(8))_0.dat" }

    static func hex(_ v: UInt64, _ width: Int) -> String {
        let s = String(v, radix: 16)
        return String(repeating: "0", count: max(0, width - s.count)) + s
    }
    static func isLowerHex(_ c: Character) -> Bool { c.isASCII && (c.isNumber || ("a"..."f").contains(c)) }
    static func isTimestamp(_ s: String) -> Bool { s.count == 14 && s.allSatisfy { $0.isASCII && $0.isNumber } }
}
