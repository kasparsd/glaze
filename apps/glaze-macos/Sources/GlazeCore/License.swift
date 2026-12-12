import Foundation
import CryptoKit

// Supporter licenses (format: docs/protocol/license-v1.md; design: docs/approach/licensing.md). A license is voluntary and enforces nothing: it
// only removes the "Unregistered" marking. Tokens are signed by the license server and checked
// offline here. The reference verifier is apps/license-server/src/token.ts; this file must give the
// same answer for every case in conformance/license/v1.json.

/// Glaze's stable product id in license tokens. Never a display name.
public enum LicenseProduct {
    public static let glaze = "backups"
}

/// What a token says, as signed by the server. Only `v`, `kid`, `lid`, `products` and `pt` are
/// required; `plan`, `seats`, `to`, `email` and `iat` are optional display fields, checked only when present.
/// Fields this version doesn't know are ignored (the signature covers the raw bytes).
public struct LicensePayload: Equatable, Codable {
    public var v: Int
    /// Which signing key.
    public var kid: String
    /// The license id (ULID).
    public var lid: String
    /// Product ids the license covers, or "*" for every Psss app.
    public var products: [String]
    /// Paid through, a UTC day "YYYY-MM-DD".
    public var pt: String
    /// Plan id, such as "family". Shown when present.
    public var plan: String?
    /// Shown, never enforced.
    public var seats: Int?
    /// The display name the buyer gave.
    public var to: String?
    /// The buyer's email address: what Find My License and Manage Subscription ask for. Shown so
    /// people remember which address they bought with.
    public var email: String?
    /// Issued at, Unix seconds.
    public var iat: Int?

    public init(v: Int = 1, kid: String, lid: String, plan: String? = nil, products: [String], seats: Int? = nil,
                to: String? = nil, email: String? = nil, iat: Int? = nil, pt: String) {
        self.v = v; self.kid = kid; self.lid = lid; self.plan = plan; self.products = products
        self.seats = seats; self.to = to; self.email = email; self.iat = iat; self.pt = pt
    }

    /// The end of the paid year: UTC midnight of `pt`.
    public var paidThrough: Date? { LicenseDay.date(from: pt) }

    /// Whether the license names this app, or every Psss app.
    public func covers(_ product: String) -> Bool {
        products.contains("*") || products.contains(product)
    }
}

/// Why a token can't be used. Same words as the server's `VerifyFailure`.
public enum LicenseFailure: String, Equatable {
    case malformed
    case unsupportedVersion = "unsupported_version"
    case unknownKey = "unknown_key"
    case badSignature = "bad_signature"
}

public enum LicenseVerification: Equatable {
    case valid(LicensePayload)
    case invalid(LicenseFailure)

    public var payload: LicensePayload? {
        if case .valid(let p) = self { return p }
        return nil
    }
}

/// Checks tokens against a table of public keys.
public struct LicenseVerifier {
    private let publicKeys: [String: String]

    /// `publicKeys` maps a `kid` to a raw 32-byte Ed25519 key, base64url.
    public init(publicKeys: [String: String]) { self.publicKeys = publicKeys }

    /// The key ids this verifier trusts, sorted. The refresh request sends them.
    public var keyIDs: [String] { publicKeys.keys.sorted() }

    /// The keys shipped in this build. To add one: run `npm run keygen` in apps/license-server,
    /// put the public half here under its `kid`, and ship that app update before the server signs
    /// with the new key. To retire a leaked key, remove its `kid`. The RFC 8032 test key used by
    /// the conformance vectors must never be in this table.
    static let productionKeys: [String: String] = [:]

    /// The shipped keys, plus the local server's key while a local server is set
    /// (`LicenseLocalServer`).
    public static let production = LicenseVerifier(publicKeys: productionKeys.merging(LicenseLocalServer.keys()) { shipped, _ in shipped })

    /// Checks a token: `PSS1` plus base58 of the payload JSON and a 64-byte signature. All
    /// whitespace is ignored. Order of checks: shape, version, key, signature, so a newer format is
    /// reported as such and not as tampering.
    public func verify(_ token: String) -> LicenseVerification {
        // JavaScript's `\s`: Unicode White_Space plus the byte order mark.
        let text = String(String.UnicodeScalarView(token.unicodeScalars.filter { !$0.properties.isWhitespace && $0.value != 0xFEFF }))
        guard text.utf16.count <= 4096, text.hasPrefix("PSS") else { return .invalid(.malformed) }
        let marker = Array(text.unicodeScalars)[3...].first
        if let marker, marker.value >= 0x32, marker.value <= 0x39 { return .invalid(.unsupportedVersion) }
        guard marker?.value == 0x31 else { return .invalid(.malformed) }
        let body = String(text.dropFirst(4))
        guard !body.isEmpty, let data = Base58.decode(body), data.count > 64 else { return .invalid(.malformed) }
        let payloadData = data.prefix(data.count - 64)
        let signature = data.suffix(64)
        guard !payloadData.starts(with: [0xEF, 0xBB, 0xBF]), String(data: payloadData, encoding: .utf8) != nil,
              let raw = try? JSONSerialization.jsonObject(with: payloadData, options: [.fragmentsAllowed]),
              let object = raw as? [String: Any],
              let version = Self.number(object["v"]) else { return .invalid(.malformed) }
        if version != 1 { return .invalid(.unsupportedVersion) }
        guard let payload = Self.payload(from: object) else { return .invalid(.malformed) }
        guard let keyText = publicKeys[payload.kid] else { return .invalid(.unknownKey) }
        guard let keyData = Base64URL.decode(keyText), let key = try? Curve25519.Signing.PublicKey(rawRepresentation: keyData),
              key.isValidSignature(signature, for: Data("PSS1".utf8) + payloadData) else {
            return .invalid(.badSignature)
        }
        return .valid(payload)
    }

    // JSON numbers only: a Bool is not a number (it isn't in JavaScript either).
    private static func number(_ value: Any?) -> Double? {
        guard let n = value as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return nil }
        return n.doubleValue
    }

    /// A non-negative integer within the range a double holds exactly (2^53 - 1), as the server's `isCount`.
    private static func integer(_ value: Any?) -> Int? {
        guard let d = number(value), d.isFinite, d == d.rounded(), d >= 0, d <= 9_007_199_254_740_991 else { return nil }
        return Int(d)
    }

    /// `^[a-z0-9][a-z0-9-]{0,31}$`
    private static func isID(_ s: String) -> Bool {
        let b = Array(s.utf8)
        guard (1...32).contains(b.count) else { return false }
        return b.enumerated().allSatisfy { i, c in
            (c >= 0x61 && c <= 0x7A) || (c >= 0x30 && c <= 0x39) || (i > 0 && c == 0x2D)
        }
    }

    /// `^\d{4}-\d{2}-\d{2}$` (ASCII digits) naming a real calendar day.
    private static func isDay(_ s: String) -> Bool {
        let b = Array(s.utf8)
        guard b.count == 10 else { return false }
        guard b.enumerated().allSatisfy({ i, c in (i == 4 || i == 7) ? c == 0x2D : (c >= 0x30 && c <= 0x39) }) else { return false }
        return LicenseDay.date(from: s) != nil
    }

    private static func payload(from o: [String: Any]) -> LicensePayload? {
        guard let kid = o["kid"] as? String, let lid = o["lid"] as? String,
              let products = o["products"] as? [Any], (1...16).contains(products.count),
              let ids = products as? [String], ids.allSatisfy({ $0 == "*" || isID($0) }),
              let pt = o["pt"] as? String, isDay(pt) else { return nil }
        // Optional fields: absent is fine; present (even null) must pass the same rules as before.
        var plan: String?, seats: Int?, to: String?, email: String?, iat: Int?
        if let raw = o["plan"] { guard let text = raw as? String, isID(text) else { return nil }; plan = text }
        if let raw = o["seats"] { guard let n = integer(raw) else { return nil }; seats = n }
        if let raw = o["to"] { guard let text = raw as? String else { return nil }; to = text }
        // 3 to 254 UTF-16 units (JavaScript's length) and an "@".
        if let raw = o["email"] {
            guard let text = raw as? String, (3...254).contains(text.utf16.count), text.contains("@") else { return nil }
            email = text
        }
        if let raw = o["iat"] { guard let n = integer(raw) else { return nil }; iat = n }
        return LicensePayload(v: 1, kid: kid, lid: lid, plan: plan, products: ids, seats: seats, to: to, email: email, iat: iat, pt: pt)
    }
}

/// What the app shows for a license.
public enum LicenseState: Equatable {
    case unregistered
    case supporter(LicensePayload)
    case ended(LicensePayload)
    case otherApp(LicensePayload)
    case notValid(LicenseFailure)

    /// Days after `pt` during which a license still counts as current. The app adds it, not the server.
    public static let graceDays = 30

    /// The state for a checked token (or none), this app's product id and today. Days are UTC
    /// "YYYY-MM-DD" strings, compared as text, as in the server's `licenseState`.
    public static func of(_ verification: LicenseVerification?, product: String, today: Date) -> LicenseState {
        guard let verification else { return .unregistered }
        switch verification {
        case .invalid(let failure): return .notValid(failure)
        case .valid(let payload):
            guard payload.covers(product) else { return .otherApp(payload) }
            guard let graceEnd = LicenseDay.adding(graceDays, to: payload.pt) else { return .ended(payload) }
            return LicenseDay.string(from: today) <= graceEnd ? .supporter(payload) : .ended(payload)
        }
    }

    /// Every state except a current supporter license shows the quiet "Unregistered" marking.
    public var showsMarking: Bool {
        if case .supporter = self { return false }
        return true
    }

    /// The license, when the token was readable.
    public var payload: LicensePayload? {
        switch self {
        case .supporter(let p), .ended(let p), .otherApp(let p): return p
        case .unregistered, .notValid: return nil
        }
    }
}

/// Testing against a license server other than my.psss.app (apps/license-server/README.md):
/// the one on this Mac (`*.localhost`, "Local") or the staging Worker (https://my.staging.psss.app,
/// "Staging").
///
/// **Test builds only.** The whole override, including the staging public key, is compiled only
/// when `GLAZE_TEST_LICENSES` is defined: debug builds (`swift run`, `swift test`, Package.swift)
/// and `make mac-build-test`. In a release build without the flag `url()` is always nil and
/// `keys()` is empty, so a shipped build talks only to my.psss.app and trusts only its own keys.
/// In a test build the override is off unless set, and only for those addresses:
///
///     defaults write net.glaze.app LicenseServerURL https://my.staging.psss.app
///     defaults write net.glaze.app LicenseServerURL http://my.psss.localhost:8787
///     defaults write net.glaze.app LicenseLocalKeys '{"dev":"<public key>"}'
///
/// Staging's key is built in, so staging needs only the URL. The environment variables
/// `GLAZE_LICENSE_URL` and `GLAZE_LICENSE_KEYS` do the same for `swift run`. These keys are
/// trusted only while the test server is set. `defaults delete net.glaze.app LicenseServerURL`
/// goes back to my.psss.app.
public enum LicenseLocalServer {
    #if GLAZE_TEST_LICENSES
    /// The staging Worker and its signing key (kid "staging"; no released build trusts it otherwise).
    public static let stagingHost = "my.staging.psss.app"
    public static let stagingKeys = ["staging": "EiReYyeE9p_QhAjNrcEcK9dbk6iXDG328r5xe5UjKMA"]

    public static func url(defaults: UserDefaults = .standard,
                           environment: [String: String] = ProcessInfo.processInfo.environment) -> URL? {
        guard let text = environment["GLAZE_LICENSE_URL"] ?? defaults.string(forKey: "LicenseServerURL"),
              let url = URL(string: text), let scheme = url.scheme?.lowercased(),
              let host = url.host?.lowercased() else { return nil }
        let local = (scheme == "http" || scheme == "https") && (host == "localhost" || host.hasSuffix(".localhost"))
        let staging = scheme == "https" && host == stagingHost && url.port == nil
        return local || staging ? url : nil
    }

    public static func keys(defaults: UserDefaults = .standard,
                            environment: [String: String] = ProcessInfo.processInfo.environment) -> [String: String] {
        guard let url = url(defaults: defaults, environment: environment) else { return [:] }
        let builtIn = url.host?.lowercased() == stagingHost ? stagingKeys : [:]
        guard let text = environment["GLAZE_LICENSE_KEYS"] ?? defaults.string(forKey: "LicenseLocalKeys"),
              let keys = try? JSONDecoder().decode([String: String].self, from: Data(text.utf8)) else { return builtIn }
        return builtIn.merging(keys) { _, set in set }
    }
    #else
    public static func url(defaults: UserDefaults = .standard,
                           environment: [String: String] = ProcessInfo.processInfo.environment) -> URL? { nil }

    public static func keys(defaults: UserDefaults = .standard,
                            environment: [String: String] = ProcessInfo.processInfo.environment) -> [String: String] { [:] }
    #endif
}

/// Addresses of the license server (https://my.psss.app).
public enum LicenseLinks {
    public static let production = URL(string: "https://my.psss.app")!
    public static let base = LicenseLocalServer.url() ?? production
    /// Checkout for a plan id: "personal" or "family".
    public static func buy(_ plan: String) -> URL { base.appendingPathComponent("buy").appendingPathComponent(plan) }
    public static let manage = base.appendingPathComponent("manage")
    public static let recover = base.appendingPathComponent("recover")
    public static let refresh = base.appendingPathComponent("v1").appendingPathComponent("refresh")
}

/// UTC days as "YYYY-MM-DD", the form tokens use.
enum LicenseDay {
    private static let calendar: Calendar = {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = TimeZone(identifier: "UTC")!
        return c
    }()

    static func string(from date: Date) -> String {
        let c = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", c.year ?? 0, c.month ?? 0, c.day ?? 0)
    }

    /// UTC midnight of the day, or nil if it isn't a real date.
    static func date(from day: String) -> Date? {
        let p = day.split(separator: "-", omittingEmptySubsequences: false)
        guard p.count == 3, let y = Int(p[0]), let m = Int(p[1]), let d = Int(p[2]) else { return nil }
        let comps = DateComponents(year: y, month: m, day: d)
        guard let date = calendar.date(from: comps) else { return nil }
        let back = calendar.dateComponents([.year, .month, .day], from: date)
        return back.year == y && back.month == m && back.day == d ? date : nil
    }

    static func adding(_ days: Int, to day: String) -> String? {
        guard let date = date(from: day), let moved = calendar.date(byAdding: .day, value: days, to: date) else { return nil }
        return string(from: moved)
    }
}

/// Base58, Bitcoin alphabet, strict: each leading "1" is one leading 0x00 byte, and text that
/// isn't the canonical encoding of what it decodes to is refused.
enum Base58 {
    private static let alphabet = Array("123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".utf8)

    static func decode(_ text: String) -> Data? {
        let chars = Array(text.utf8)
        var index = [UInt8: UInt32]()
        for (i, c) in alphabet.enumerated() { index[c] = UInt32(i) }
        let zeros = chars.prefix(while: { $0 == 0x31 }).count
        var little = [UInt8]()
        for c in chars[zeros...] {
            guard let value = index[c] else { return nil }
            var carry = value
            for j in little.indices {
                carry += UInt32(little[j]) * 58
                little[j] = UInt8(carry & 0xFF)
                carry >>= 8
            }
            while carry > 0 { little.append(UInt8(carry & 0xFF)); carry >>= 8 }
        }
        let data = Data(repeating: 0, count: zeros) + Data(little.reversed())
        return encode(data) == text ? data : nil
    }

    static func encode(_ data: Data) -> String {
        let bytes = [UInt8](data)
        let zeros = bytes.prefix(while: { $0 == 0 }).count
        var digits = [UInt8]() // little-endian
        for byte in bytes[zeros...] {
            var carry = UInt32(byte)
            for j in digits.indices {
                carry += UInt32(digits[j]) << 8
                digits[j] = UInt8(carry % 58)
                carry /= 58
            }
            while carry > 0 { digits.append(UInt8(carry % 58)); carry /= 58 }
        }
        return String(repeating: "1", count: zeros) + String(decoding: digits.reversed().map { alphabet[Int($0)] }, as: UTF8.self)
    }
}

/// Strict unpadded base64url (RFC 4648 §5), for the public keys: anything padded or not canonical is refused.
enum Base64URL {
    static func decode(_ text: String) -> Data? {
        guard text.utf8.allSatisfy({ ($0 >= 0x41 && $0 <= 0x5A) || ($0 >= 0x61 && $0 <= 0x7A) || ($0 >= 0x30 && $0 <= 0x39) || $0 == 0x2D || $0 == 0x5F }),
              text.utf8.count % 4 != 1 else { return nil }
        var b64 = text.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        b64 += String(repeating: "=", count: (4 - b64.utf8.count % 4) % 4)
        guard let data = Data(base64Encoded: b64), encode(data) == text else { return nil }
        return data
    }

    static func encode(_ data: Data) -> String {
        data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }
}
