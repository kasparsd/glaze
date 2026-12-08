import Foundation

/// The Backblaze restore DOWNLOAD side. Byte-for-byte port of
/// `packages/protocol-ts/src/bzftp.ts` (see docs/protocol/capture-log.md §8, spec.md §6).
///
/// Two restore transports:
///  1. Zip restore (modern, live-verified §8b): the server prepares a standard ZIP — already
///     DECRYPTED with the escrowed key on a default account — into a B2 bucket and returns a signed
///     B2 download URL. Downloading is a plain HTTPS GET; the body is an ordinary ZIP.
///     `parseRestoreZipUrl` parses that URL.
///  2. bzftp downloader transport (older, `restorezipdownloadex`, §8c): a byte-ranged/resumable
///     stream wrapped in `bzftp` framing. `decodeBzftp` strips the framing and verifies SHA-1.
///
/// No account key is needed to restore a default account: Backblaze decrypts server-side. A client
/// that holds its own keys (spec §4) restores from its own ciphertext instead. Pure Foundation
/// (SHA-1 via `LiveWire.sha1`), so it builds anywhere.
public enum BzFtp {

    /// 24-byte prelude on a `bzftp` stream.
    public static let prelude = Data("bzftp001t_aaaaaabzftp002".utf8)
    static let shaMarker = Data("bzftpsha".utf8)   // 8
    static let endMarker = Data("bzftpend".utf8)   // 8
    /// Postlude length: `bzftpsha`(8) + 40 hex SHA-1 chars + `bzftpend`(8).
    public static let postludeLen = 8 + 40 + 8

    public struct DecodedBzftp: Sendable {
        public let body: Data           // inner payload (a ZIP for a zip-style restore)
        public let claimedSha1: String  // SHA-1 (40 hex) the postlude asserts over `body`
        public let sha1Valid: Bool      // claimedSha1 == sha1(body)
    }

    private static func hex(_ d: Data) -> String { d.map { String(format: "%02x", $0) }.joined() }

    /// Strip the `bzftp` prelude + postlude and verify the trailing SHA-1 over the body.
    /// Throws (never traps) on a too-short or malformed frame.
    public static func decodeBzftp(_ buf: Data) throws -> DecodedBzftp {
        let b = [UInt8](buf)
        guard b.count >= prelude.count + postludeLen else { throw BZError.format("bzftp: frame too short") }
        guard Data(b[0..<prelude.count]) == prelude else { throw BZError.format("bzftp: missing prelude") }
        let afterPre = Array(b[prelude.count...])
        let split = afterPre.count - postludeLen
        let body = Data(afterPre[0..<split])
        let post = Array(afterPre[split...])
        guard Data(post[0..<8]) == shaMarker, Data(post[48...]) == endMarker else {
            throw BZError.format("bzftp: missing/malformed postlude")
        }
        let claimedSha1 = String(decoding: post[8..<48], as: UTF8.self)
        return DecodedBzftp(body: body, claimedSha1: claimedSha1, sha1Valid: hex(LiveWire.sha1(body)) == claimedSha1)
    }

    /// Build a `bzftp` frame around a body (inverse of `decodeBzftp`) — for tests / an emulator.
    public static func encodeBzftp(_ body: Data) -> Data {
        var out = Data(capacity: prelude.count + body.count + postludeLen)
        out.append(prelude)
        out.append(body)
        out.append(shaMarker)
        out.append(Data(hex(LiveWire.sha1(body)).utf8))
        out.append(endMarker)
        return out
    }

    /// A parsed Zip-restore download URL.
    public struct RestoreZipRef: Sendable, Equatable {
        public let host: String        // f000.backblazeb2.com
        public let bucket: String      // b2-zipRestoreStorage-000
        public let hguid: String
        public let restoreId: String   // 34-digit numeric id
        public let name: String        // restore zip name
        public let tokenKind: String   // auth token prefix, e.g. "3" (B2 download capability)
    }

    /// Parse a prepared Zip-restore download URL of the shape
    /// `https://{host}/file/{bucket}/{hguid}/{restoreId}/{name}.zip?Authorization=3_..._dnld`.
    /// `name` is percent-decoded like `decodeURIComponent`.
    public static func parseRestoreZipUrl(_ url: String) throws -> RestoreZipRef {
        guard let comps = URLComponents(string: url), let host = comps.host else {
            throw BZError.format("not a URL")
        }
        let parts = comps.percentEncodedPath.split(separator: "/", omittingEmptySubsequences: true).map(String.init)
        guard parts.first == "file", parts.count >= 5 else { throw BZError.format("not a B2 zip-restore URL") }
        let authorization = comps.queryItems?.first(where: { $0.name == "Authorization" })?.value ?? ""
        let encodedName = parts[4...].joined(separator: "/")
        let name = encodedName.removingPercentEncoding ?? encodedName
        return RestoreZipRef(
            host: host, bucket: parts[1], hguid: parts[2], restoreId: parts[3],
            name: name, tokenKind: authorization.split(separator: "_", maxSplits: 1).first.map(String.init) ?? ""
        )
    }
}
