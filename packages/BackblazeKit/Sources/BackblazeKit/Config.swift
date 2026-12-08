import Foundation

/// Which datacenter environment the client talks to. Mirrors the compiled-in
/// TLD switch found in the real `bztransmit` (prod/dev/staging/org).
public enum BZEnvironment: String, Codable, Sendable {
    case production   // backblaze.com
    case development  // backblaze.xyz
    case staging1     // backblaze.net
    case staging2     // backblaze.pet
    case emulator     // local docker-compose stack

    public var tld: String {
        switch self {
        case .production: return "backblaze.com"
        case .development: return "backblaze.xyz"
        case .staging1: return "backblaze.net"
        case .staging2: return "backblaze.pet"
        case .emulator: return "localhost"
        }
    }
}

/// Endpoints for the two server tiers.
///   - `caBaseURL`  → designated-authority control cluster (caNNN.<tld>)
///   - `b2BaseURL`  → B2 storage / vault + restore         (apiNNN.backblazeb2.<tld>)
public struct BZEndpoints: Sendable {
    public var caBaseURL: URL
    public var b2BaseURL: URL

    public init(caBaseURL: URL, b2BaseURL: URL) {
        self.caBaseURL = caBaseURL
        self.b2BaseURL = b2BaseURL
    }

    /// Points at the local docker-compose emulator (ca-cluster:8081, b2-api:8082).
    public static let emulator = BZEndpoints(
        caBaseURL: URL(string: "http://localhost:8081")!,
        b2BaseURL: URL(string: "http://localhost:8082")!
    )

    /// Production defaults (illustrative; a real client is assigned a specific
    /// caNNN pod and B2 api host at licensing time).
    public static func production(caPod: String = "ca000") -> BZEndpoints {
        BZEndpoints(
            caBaseURL: URL(string: "https://\(caPod).backblaze.com")!,
            b2BaseURL: URL(string: "https://api000.backblazeb2.com")!
        )
    }
}

/// Where the client keeps its local state on disk. Mirrors the real layout
/// under /Library/Backblaze.bzpkg/bzdata/ (see architecture map §5).
public struct BZPaths: Sendable {
    public var root: URL                 // bzdata/
    public var datacenter: URL           // bzdata/bzbackup/bzdatacenter/  (bz_todo/bz_done)
    public var reports: URL              // bzdata/bzreports/
    public var fileLists: URL            // bzdata/bzfilelists/
    public var keys: URL                 // bzdata/keys/ (PEK private key, local-only)

    public init(root: URL) {
        self.root = root
        self.datacenter = root.appendingPathComponent("bzbackup/bzdatacenter", isDirectory: true)
        self.reports = root.appendingPathComponent("bzreports", isDirectory: true)
        self.fileLists = root.appendingPathComponent("bzfilelists", isDirectory: true)
        self.keys = root.appendingPathComponent("keys", isDirectory: true)
    }

    public func createAll() throws {
        for d in [root, datacenter, reports, fileLists, keys] {
            try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        }
    }

    /// Default production location; override for tests/dev.
    public static let `default` = BZPaths(
        root: URL(fileURLWithPath: "/Library/Backblaze.bzpkg/bzdata", isDirectory: true)
    )
}

/// The persisted identity a client obtains at install/sign-in time.
public struct BZIdentity: Codable, Sendable {
    public var hexAccountId: String
    public var authToken: String        // bz_v5_auth_token
    public var hostGuid: String
    public var region: String
    public var environment: BZEnvironment

    public init(hexAccountId: String, authToken: String, hostGuid: String, region: String, environment: BZEnvironment) {
        self.hexAccountId = hexAccountId
        self.authToken = authToken
        self.hostGuid = hostGuid
        self.region = region
        self.environment = environment
    }
}
