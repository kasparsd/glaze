import Foundation
import BackblazeKit
import Security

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
            case "push":     try await push(rest)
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

    static func isProduction(_ args: [String]) -> Bool { opt(args, "env") == "production" }

    static func prompt(_ q: String, secret: Bool = false) -> String {
        if secret, let p = getpass(q) { return String(cString: p) }
        print(q, terminator: ""); return readLine()?.trimmingCharacters(in: .whitespaces) ?? ""
    }

    /// Production sign-in: the captured personal flow (B2 session → at_install_time_add_host).
    static func signinProduction(_ args: [String], email: String, host: String) async throws {
        let paths = dataRoot(args); try paths.createAll()
        let live = LiveClient(session: lowPrioritySession())
        let auth = AuthController(client: DatacenterClient(endpoints: .production()), paths: paths, environment: .production)
        let env = ProcessInfo.processInfo.environment
        let id = try await auth.signInProduction(email: email, deviceName: host, live: live) { challenge in
            if challenge == "password" { return env["BZ_PASSWORD"] ?? prompt("password: ", secret: true) }
            return env["BZ_CODE"] ?? prompt("\(challenge) code: ")
        }
        print("registered: account=\(id.accountId) cluster=\(id.clusterNum) hguid=\(id.hguid) license=\(id.license ?? "-")")
        print("RSA key stored at \(paths.keys.path)/pek_private.der (escrowed to the DC in default mode)")
    }

    /// push <files…> --env production: sync_host_info → get_b1_upload_urls → upload_batch_of_files.
    static func push(_ args: [String]) async throws {
        guard isProduction(args) else { throw BZError.api("push is the production upload path; pass --env production") }
        let paths = dataRoot(args)
        let auth = AuthController(client: DatacenterClient(endpoints: .production()), paths: paths, environment: .production)
        guard let id = auth.loadLiveIdentity() else { throw BZError.api("not registered — run `bzclient signin --env production` first") }
        let files = positionals(args)
        guard !files.isEmpty else { throw BZError.api("provide at least one file") }

        let live = LiveClient(identity: id, session: lowPrioritySession())
        let hs = try await live.syncHostInfo(bzchk: opt(args, "bzchk") ?? "1234")
        let targets = try await live.getUploadTargets(hs)
        let base = UInt64(Date().timeIntervalSince1970 * 1000) * 1000
        let ts: String = {
            var c = Calendar(identifier: .gregorian); c.timeZone = TimeZone(identifier: "UTC")!
            let d = c.dateComponents([.year, .month, .day, .hour, .minute, .second], from: Date())
            return String(format: "%04d%02d%02d%02d%02d%02d", d.year!, d.month!, d.day!, d.hour!, d.minute!, d.second!)
        }()
        // Upload payload = flag + IV(16) + AES-128-CBC ciphertext + 0x71. The pod checks only the
        // final 0x71 byte (plus the JAMCRC trailer and both SHA-1s, which buildBzffChunk computes);
        // the rest is stored opaquely, so our own key works — see docs/protocol/spec.md.
        // Type digit is 0 for the batch's lead entry, 1 for the rest. NOTE: this one-shot verb
        // discards the per-file key; use the Rust `bzclient backup` for restorable backups.
        var prepared: [LiveWire.Bzmany2Entry] = []
        for (i, f) in files.enumerated() {
            let data = try Data(contentsOf: URL(fileURLWithPath: f))
            let fileId = base + UInt64(i)
            let fek = BZCrypto.randomBytes(16), iv = BZCrypto.randomBytes(16)
            var ivAndCipher = iv
            ivAndCipher.append(try BZCrypto.aesEncrypt(data, key: fek, iv: iv))   // 16 + n·16 → multiple of 16
            let payload = try LiveWire.frameUploadPayload(ivAndCiphertext: ivAndCipher)
            prepared.append(try LiveWire.buildBzffChunk(typeDigit: i == 0 ? 0 : 1, hguid: id.hguid,
                                                        fileId: fileId, timestamp: ts, payload: payload))
        }
        let t = try await live.uploadBatchOfFiles(hs, targets: targets) { target in
            try LiveWire.encodeBzmany2(fguid: try LiveWire.fguid(hguid: id.hguid, cvt: target.cvt), entries: prepared)
        }
        print("uploaded \(prepared.count) file(s) → \(t.url) (\(t.cvt)) result=true")
    }

    static func signin(_ args: [String]) async throws {
        guard let email = opt(args, "email") else { throw BZError.api("--email required") }
        let host = opt(args, "host") ?? ProcessInfo.processInfo.hostName
        if isProduction(args) { return try await signinProduction(args, email: email, host: host) }
        let (client, paths, env) = try makeClient(args)
        let auth = AuthController(client: client, paths: paths, environment: env)
        let id = try await auth.signIn(email: email, hostname: host)
        print("signed in: account=\(id.hexAccountId) host=\(id.hostGuid) token=\(id.authToken.prefix(12))… env=\(env.rawValue)")
        print("PEK keypair stored at \(paths.keys.path)/pek_private.der (keep this safe — it decrypts restores)")
    }

    static func makeEngine(_ args: [String]) throws -> (BackupEngine, DatacenterClient, BZPaths) {
        if isProduction(args) {
            throw BZError.api("this verb targets the emulator surface; on production use `signin` and `push` (docs/protocol/capture-log.md)")
        }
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
        print("datacenter clientversion: \(v.contains("<clientversion") ? "reachable" : v)")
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
        positionals(args).map { URL(fileURLWithPath: $0, isDirectory: true) }
    }
    /// Options that take no value. Every other `--name` consumes the next argument.
    static let booleanOptions: Set<String> = []
    /// Arguments that are neither an option nor an option's value, walked by position (a path
    /// that happens to equal some option's value is still a path). `--` ends option parsing.
    static func positionals(_ args: [String]) -> [String] {
        var out: [String] = []
        var i = 0
        while i < args.count {
            let a = args[i]
            if a == "--" { out.append(contentsOf: args[(i + 1)...]); break }
            if a.hasPrefix("--") {
                i += (booleanOptions.contains(String(a.dropFirst(2))) || a.contains("=")) ? 1 : 2
                continue
            }
            out.append(a); i += 1
        }
        return out
    }
    static func requireRoots(_ roots: [URL]) throws {
        if roots.isEmpty { throw BZError.api("provide at least one path to back up") }
    }

    static func usage() {
        print("""
        bzclient <command> [paths…] [--options]

        commands:
          signin   --email <addr> [--host <name>] [--env emulator|production] [--ca URL --b2 URL]
                   production: B2 session (password → SMS; BZ_PASSWORD/BZ_CODE or prompts) +
                   at_install_time_add_host (client hguid, RSA key escrowed inline)
          push      <files…> --env production [--bzchk X]
                   sync_host_info → get_b1_upload_urls → upload_batch_of_files (bz_many_files_2)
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
