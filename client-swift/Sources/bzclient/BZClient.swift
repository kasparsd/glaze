import Foundation
import BackblazeKit

/// bzclient — a thin CLI over BackblazeKit. Verbs echo the real tool's surface
/// (signin / backup / watch / status / restore) but the engine underneath is
/// the event-driven, dirty-gated, parallel design (see README).
@main
struct BZClient {
    static func main() async {
        let args = Array(CommandLine.arguments.dropFirst())
        guard let cmd = args.first else { usage(); exit(2) }
        let rest = Array(args.dropFirst())
        do {
            switch cmd {
            case "signin":   try await signin(rest)
            case "reconcile":try await reconcile(rest)
            case "backup":   try await backup(rest)
            case "watch":    try await watch(rest)
            case "status":   try await status(rest)
            case "restore":  try await restore(rest)
            case "version":  print("bzclient 0.1 — protocol 10.0.4.1082")
            default: usage(); exit(2)
            }
        } catch {
            FileHandle.standardError.write(Data("error: \(error)\n".utf8))
            exit(1)
        }
    }

    // MARK: shared setup

    static func opt(_ args: [String], _ name: String) -> String? {
        guard let i = args.firstIndex(of: "--\(name)"), i + 1 < args.count else { return nil }
        return args[i + 1]
    }
    static func dataRoot(_ args: [String]) -> BZPaths {
        let root = opt(args, "data").map { URL(fileURLWithPath: $0, isDirectory: true) }
            ?? URL(fileURLWithPath: NSHomeDirectory() + "/.bzclient", isDirectory: true)
        return BZPaths(root: root)
    }
    static func endpoints(_ args: [String]) -> (BZEndpoints, BZEnvironment) {
        switch opt(args, "env") ?? "emulator" {
        case "production": return (.production(), .production)
        default:
            if let ca = opt(args, "ca"), let b2 = opt(args, "b2"),
               let caU = URL(string: ca), let b2U = URL(string: b2) {
                return (BZEndpoints(caBaseURL: caU, b2BaseURL: b2U), .emulator)
            }
            return (.emulator, .emulator)
        }
    }
    static func makeClient(_ args: [String]) throws -> (DatacenterClient, BZPaths, BZEnvironment) {
        let paths = dataRoot(args); try paths.createAll()
        let (eps, env) = endpoints(args)
        let client = DatacenterClient(endpoints: eps, session: lowPrioritySession())
        if let id = AuthController(client: client, paths: paths, environment: env).loadIdentity() {
            client.identity = id
        }
        return (client, paths, env)
    }
    /// URLSession tuned to be a good neighbour: background QoS, capped concurrency.
    static func lowPrioritySession() -> URLSession {
        let cfg = URLSessionConfiguration.default
        cfg.httpMaximumConnectionsPerHost = 6
        cfg.networkServiceType = .background
        cfg.waitsForConnectivity = true
        return URLSession(configuration: cfg)
    }

    // MARK: verbs

    static func signin(_ args: [String]) async throws {
        guard let email = opt(args, "email") else { throw BZError.api("--email required") }
        let host = opt(args, "host") ?? ProcessInfo.processInfo.hostName
        let (client, paths, env) = try makeClient(args)
        let auth = AuthController(client: client, paths: paths, environment: env)
        let id = try await auth.signIn(email: email, hostname: host)
        print("signed in: account=\(id.hexAccountId) host=\(id.hostGuid) token=\(id.authToken.prefix(12))… env=\(env.rawValue)")
        print("PEK keypair stored at \(paths.keys.path)/pek_private.der (keep this safe — it decrypts restores)")
    }

    static func makeEngine(_ args: [String]) throws -> (BackupEngine, DatacenterClient, BZPaths) {
        let (client, paths, _) = try makeClient(args)
        guard client.identity != nil else { throw BZError.api("not signed in — run `bzclient signin --email …` first") }
        let index = try IndexStore(path: paths.root.appendingPathComponent("index.sqlite"))
        let engine = try BackupEngine(client: client, index: index, paths: paths)
        return (engine, client, paths)
    }

    static func reconcile(_ args: [String]) async throws {
        let roots = pathArgs(args); try requireRoots(roots)
        let (engine, _, _) = try makeEngine(args)
        engine.reconcile(roots: roots)
        let c = engine.index.counts()
        print("reconcile done — indexed total=\(c.total) pending=\(c.pending)")
    }

    static func backup(_ args: [String]) async throws {
        let roots = pathArgs(args); try requireRoots(roots)
        let (engine, _, _) = try makeEngine(args)
        print("reconciling \(roots.count) root(s)…")
        engine.reconcile(roots: roots)
        print("uploading (hashConcurrency=\(engine.hashConcurrency))…")
        let r = try await engine.processPending()
        print("done — uploaded=\(r.uploaded) deduped=\(r.deduped) bytes=\(r.bytesUploaded)")
    }

    static func watch(_ args: [String]) async throws {
        let roots = pathArgs(args); try requireRoots(roots)
        let (engine, _, _) = try makeEngine(args)
        engine.reconcile(roots: roots)              // seed once
        _ = try await engine.processPending()       // clear backlog
        let watcher = engine.startWatching(roots: roots, sinceEventId: UInt64.max) // kFSEventStreamEventIdSinceNow
        print("watching \(roots.map{$0.path}.joined(separator: ", ")) — Ctrl-C to stop")
        // Drain periodically as events arrive. Low-frequency timer, not a scan loop.
        while true {
            try await Task.sleep(nanoseconds: 2_000_000_000)
            let r = try await engine.processPending()
            if r.uploaded > 0 || r.deduped > 0 {
                print("…synced uploaded=\(r.uploaded) deduped=\(r.deduped) bytes=\(r.bytesUploaded)")
            }
            _ = watcher
        }
    }

    static func status(_ args: [String]) async throws {
        let (engine, client, _) = try makeEngine(args)
        let c = engine.index.counts()
        let v = (try? await client.fetchClientVersionXML()) ?? "<unreachable>"
        print("account=\(client.identity?.hexAccountId ?? "-")  host=\(client.identity?.hostGuid ?? "-")")
        print("index: total=\(c.total) uploaded=\(c.uploaded) pending=\(c.pending)")
        print("datacenter clientversion: \(v.contains("current_version") ? "reachable" : v)")
    }

    static func restore(_ args: [String]) async throws {
        guard let fguid = opt(args, "fguid"), let out = opt(args, "out") else {
            throw BZError.api("--fguid and --out required")
        }
        let (client, paths, _) = try makeClient(args)
        let bzffData = try await client.downloadBzff(fguid: fguid)
        let bzff = try Bzff.decode(bzffData)
        let priv = try BZCrypto.loadPrivateKey(from: paths.keys.appendingPathComponent("pek_private.der"))
        let fek = try BZCrypto.unsealFEK(bzff.sealedFEK, with: priv)
        let plaintext = try BZCrypto.aesDecrypt(bzff.cipher, key: fek, iv: bzff.iv)
        try plaintext.write(to: URL(fileURLWithPath: out))
        print("restored \(plaintext.count) bytes → \(out)")
    }

    // MARK: utils

    static func pathArgs(_ args: [String]) -> [URL] {
        args.filter { !$0.hasPrefix("--") }
            .filter { !isOptionValue($0, in: args) }
            .map { URL(fileURLWithPath: $0, isDirectory: true) }
    }
    static func isOptionValue(_ s: String, in args: [String]) -> Bool {
        guard let i = args.firstIndex(of: s), i > 0 else { return false }
        return args[i - 1].hasPrefix("--")
    }
    static func requireRoots(_ roots: [URL]) throws {
        if roots.isEmpty { throw BZError.api("provide at least one path to back up") }
    }

    static func usage() {
        print("""
        bzclient <command> [paths…] [--options]

        commands:
          signin   --email <addr> [--host <name>] [--env emulator|production] [--ca URL --b2 URL]
          reconcile <paths…>      one-time index seed (stat only, no hashing)
          backup    <paths…>      reconcile + upload changed files
          watch     <paths…>      event-driven continuous backup (FSEvents)
          status                  show index + datacenter reachability
          restore   --fguid <id> --out <file>
          version

        common: --data <dir>   local state dir (default ~/.bzclient)
        """)
    }
}
