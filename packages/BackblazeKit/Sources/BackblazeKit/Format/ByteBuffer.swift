import Foundation

public enum BZError: Error, CustomStringConvertible {
    case crypto(String)
    case format(String)
    case api(String)
    case io(String)

    public var description: String {
        switch self {
        case .crypto(let m): return "crypto: \(m)"
        case .format(let m): return "format: \(m)"
        case .api(let m): return "api: \(m)"
        case .io(let m): return "io: \(m)"
        }
    }
}

/// Little-endian byte writer, matching the Node codec's `writeUInt*LE`.
public struct ByteWriter {
    public private(set) var data = Data()
    public init() {}

    public mutating func append(_ d: Data) { data.append(d) }
    public mutating func appendASCII(_ s: String) { data.append(s.data(using: .ascii)!) }

    public mutating func u16(_ v: UInt16) {
        data.append(UInt8(v & 0xff)); data.append(UInt8((v >> 8) & 0xff))
    }
    public mutating func u32(_ v: UInt32) {
        for i in 0..<4 { data.append(UInt8((v >> (8 * UInt32(i))) & 0xff)) }
    }
    public mutating func u64(_ v: UInt64) {
        for i in 0..<8 { data.append(UInt8((v >> (8 * UInt64(i))) & 0xff)) }
    }
}

/// Little-endian byte reader.
public struct ByteReader {
    private let data: Data
    public private(set) var offset: Int
    public init(_ data: Data) { self.data = data; self.offset = 0 }

    public var remaining: Int { data.count - offset }

    public mutating func take(_ n: Int) throws -> Data {
        guard offset + n <= data.count else { throw BZError.format("unexpected EOF") }
        defer { offset += n }
        return data.subdata(in: offset..<(offset + n))
    }
    public mutating func u16() throws -> UInt16 {
        let d = try take(2); return UInt16(d[d.startIndex]) | (UInt16(d[d.startIndex + 1]) << 8)
    }
    public mutating func u32() throws -> UInt32 {
        let d = try take(4); var v: UInt32 = 0
        for i in 0..<4 { v |= UInt32(d[d.startIndex + i]) << (8 * UInt32(i)) }
        return v
    }
    public mutating func u64() throws -> UInt64 {
        let d = try take(8); var v: UInt64 = 0
        for i in 0..<8 { v |= UInt64(d[d.startIndex + i]) << (8 * UInt64(i)) }
        return v
    }
}
