import Foundation
import Network

/// Authentication, mirroring the real client's model (architecture map §3.4):
///   • password / create-account  → a bz_v5 bearer token, persisted locally
///   • SSO                         → datacenter-supplied authorize URL + a
///                                   loopback web server that catches ?code=
/// There is NO embedded OAuth client_id; the authorize URL is issued by the DC.
public final class AuthController {
    public let client: DatacenterClient
    public let paths: BZPaths
    public let environment: BZEnvironment

    public init(client: DatacenterClient, paths: BZPaths, environment: BZEnvironment) {
        self.client = client
        self.paths = paths
        self.environment = environment
    }

    private var identityURL: URL { paths.root.appendingPathComponent("identity.json") }

    public func loadIdentity() -> BZIdentity? {
        guard let data = try? Data(contentsOf: identityURL) else { return nil }
        return try? JSONDecoder().decode(BZIdentity.self, from: data)
    }

    public func saveIdentity(_ id: BZIdentity) throws {
        try paths.createAll()
        try JSONEncoder().encode(id).write(to: identityURL, options: [.atomic, .completeFileProtection])
        client.identity = id
    }

    /// EMULATOR flow: create account with email, then register the RSA public key via
    /// set_pek. (Production uses `signInProduction` — the Groups endpoint this calls needs a
    /// server-minted groupToken and is not the personal path.)
    @discardableResult
    public func signIn(email: String, hostname: String, region: String = "us-west") async throws -> BZIdentity {
        let id = try await client.createAccount(email: email, region: region,
                                                hostname: hostname, environment: environment)
        try saveIdentity(id)

        // Generate + persist the PEK keypair, register the public half.
        try paths.createAll()
        let keyURL = paths.keys.appendingPathComponent("pek_private.der")
        let priv: SecKey
        if FileManager.default.fileExists(atPath: keyURL.path) {
            priv = try BZCrypto.loadPrivateKey(from: keyURL)
        } else {
            let kp = try BZCrypto.generateRSAKeyPair()
            try BZCrypto.savePrivateKey(kp.priv, to: keyURL)
            priv = kp.priv
        }
        guard let pub = SecKeyCopyPublicKey(priv) else { throw BZError.crypto("no public key") }
        try await client.setPEK(publicKeyPEM: try BZCrypto.exportPublicKeyPEM(pub))
        return id
    }

    // MARK: production (docs/protocol/capture-log.md)

    private var liveIdentityURL: URL { paths.root.appendingPathComponent("live-identity.json") }

    public func loadLiveIdentity() -> LiveIdentity? {
        guard let data = try? Data(contentsOf: liveIdentityURL) else { return nil }
        return try? JSONDecoder().decode(LiveIdentity.self, from: data)
    }

    /// The real personal-client install flow: B2 session sign-in (password → SMS/TOTP via
    /// `answer`), generate an RSA-2048 key locally, then `at_install_time_add_host` with a
    /// client-generated hguid and the private key escrowed inline. No groupToken, no set_pek.
    @discardableResult
    public func signInProduction(email: String, deviceName: String, live: LiveClient,
                                 answer: (String) async throws -> String) async throws -> LiveIdentity {
        let session = try await live.signIn(email: email, deviceName: deviceName, answer: answer)
        try paths.createAll()
        let keyURL = paths.keys.appendingPathComponent("pek_private.der")
        let priv: SecKey
        if FileManager.default.fileExists(atPath: keyURL.path) {
            priv = try BZCrypto.loadPrivateKey(from: keyURL)
        } else {
            priv = try BZCrypto.generateRSAKeyPair().priv
            try BZCrypto.savePrivateKey(priv, to: keyURL)
        }
        // ASSUMED: the real client's 12-hex machine id is a NIC MAC (redacted in the capture);
        // any stable 12-hex works for nqhost, so derive one from a fresh random value.
        let machine = String(LiveWire.generateHguid().prefix(12))
        let id = try await live.registerHost(session, privateKeyPKCS1PEM: try BZCrypto.exportPrivateKeyPKCS1PEM(priv),
                                             machineId12: machine)
        try JSONEncoder().encode(id).write(to: liveIdentityURL, options: [.atomic, .completeFileProtection])
        return id
    }

    /// SSO: open `ssoUrlToUse` (returned by the DC) in the browser, then run a
    /// loopback server to receive the redirect and pull out the `code`.
    /// Returns the captured authorization code; the caller exchanges it via the
    /// DC's present-sso-credentials step.
    public func runSSOLoopback(timeout: TimeInterval = 300) async throws -> (code: String, state: String?, port: UInt16) {
        let listener = try NWListener(using: .tcp)
        var captured: (String, String?)? = nil
        let sem = DispatchSemaphore(value: 0)

        listener.newConnectionHandler = { conn in
            conn.start(queue: .global(qos: .userInitiated))
            conn.receive(minimumIncompleteLength: 1, maximumLength: 64 * 1024) { data, _, _, _ in
                if let data, let req = String(data: data, encoding: .utf8),
                   let line = req.split(separator: "\r\n").first {
                    // GET /?code=XYZ&state=ABC HTTP/1.1
                    let parts = line.split(separator: " ")
                    if parts.count >= 2, let comps = URLComponents(string: "http://localhost\(parts[1])") {
                        let code = comps.queryItems?.first(where: { $0.name == "code" })?.value
                        let state = comps.queryItems?.first(where: { $0.name == "state" })?.value
                        if let code { captured = (code, state) }
                    }
                }
                let body = AuthController.ssoSuccessHTML
                let resp = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: \(body.utf8.count)\r\nConnection: close\r\n\r\n\(body)"
                conn.send(content: resp.data(using: .utf8), completion: .contentProcessed { _ in
                    conn.cancel(); sem.signal()
                })
            }
        }
        listener.start(queue: .global(qos: .userInitiated))

        // Wait for the port to be assigned.
        var port: UInt16 = 0
        for _ in 0..<50 { if let p = listener.port?.rawValue { port = p; break }; try await Task.sleep(nanoseconds: 20_000_000) }
        guard port != 0 else { listener.cancel(); throw BZError.api("could not open SSO loopback port") }

        // The caller is expected to open `https://<dc>/sso?...&redirect_uri=http://localhost:<port>`.
        // Here we just wait for the browser to hit us back.
        let deadline = DispatchTime.now() + timeout
        let result = sem.wait(timeout: deadline)
        listener.cancel()
        guard result == .success, let (code, state) = captured else {
            throw BZError.api("SSO loopback timed out after \(Int(timeout))s")
        }
        return (code, state, port)
    }

    static let ssoSuccessHTML = """
    <!doctype html><html><head><meta charset="utf-8"><title>Signed in</title>
    <style>body{font-family:-apple-system,system-ui,sans-serif;text-align:center;padding:4rem;color:#222}
    .ok{font-size:3rem;color:#0a7d33}</style></head>
    <body><div class="ok">&#10003;</div><h2>You're signed in</h2>
    <p>You can close this tab and return to the app.</p></body></html>
    """
}
