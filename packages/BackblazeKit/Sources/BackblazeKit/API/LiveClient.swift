import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// The PRODUCTION personal-backup flow, as captured on the wire (docs/protocol/capture-log.md).
/// Replaces the disproven Groups model (`create_account_in_group_and_add_backup_client`
/// + `set_pek` + server-minted groupToken), which `DatacenterClient` still speaks for
/// the local emulator.
///
///   b2_create_session → b2_present_credentials ×N (password, sms|totp)     [AUTH]
///     → at_install_time_add_host (client hguid + inline-escrowed RSA key)   [REGISTER]
///     → sync_host_info (→ bz_upload_url, bz_auth_token, bz_cvt)             [SESSION]
///     → get_b1_upload_urls (→ rotating pod targets)
///     → POST pod…/api/upload_batch_of_files (bz_many_files_2)  result=true  [STORE]
///
/// Mirrors packages/protocol-ts/src/production.ts (which has an in-process wire-conformance suite).

public struct LiveEndpoints: Codable, Sendable {
    public var b2SessionURL: URL   // api.backblazeb2.com — b2_create_session only
    public var caBaseURL: URL      // ca<cluster>.backblaze.com — registration + control plane
    public var b2ApiURL: URL       // api<cluster>.backblazeb2.com — present_credentials, get_b1_upload_urls

    public init(b2SessionURL: URL, caBaseURL: URL, b2ApiURL: URL) {
        self.b2SessionURL = b2SessionURL; self.caBaseURL = caBaseURL; self.b2ApiURL = b2ApiURL
    }

    public static func production(cluster: String = "000") -> LiveEndpoints {
        LiveEndpoints(b2SessionURL: URL(string: "https://api.backblazeb2.com")!,
                      caBaseURL: URL(string: "https://ca\(cluster).backblaze.com")!,
                      b2ApiURL: URL(string: "https://api\(cluster).backblazeb2.com")!)
    }
}

/// Persisted after a successful install-time registration.
public struct LiveIdentity: Codable, Sendable {
    public var accountId: String
    public var clusterNum: String
    public var hguid: String          // 24 hex, CLIENT-generated
    public var nqhost: String         // "<12hex>_<YYYY>_<MM>_<DD>"
    public var authToken: String      // B2 session token (`Authorization` at registration)
    public var clientToken: String?   // "ct_1_…"
    public var license: String?
    public var endpoints: LiveEndpoints
}

/// Per-backup-pass session minted by sync_host_info.
public struct HostSession: Sendable {
    public let bzAuthToken: String
    public let bzUploadURL: String
    public let bzCvt: String
    public let licenseStatus: String
    public let attributes: [String: String]
}

public struct UploadTarget: Codable, Sendable { public let cvt: String; public let url: String }

public struct AccountProfile: Sendable {
    public let accountId: String
    public let clusterNum: String
}

public struct B2Session: Sendable {
    public var authToken: String
    public var apiUrl: URL
    public var challenge: String?
    public var isAuthenticated: Bool
    public var clientToken: String?
    public var accountProfile: AccountProfile?
}

public final class LiveClient {
    public private(set) var endpoints: LiveEndpoints
    public var identity: LiveIdentity?
    public let version: String
    private let session: URLSession

    public init(endpoints: LiveEndpoints = .production(), identity: LiveIdentity? = nil,
                version: String = LiveWire.clientVersion, session: URLSession = .shared) {
        self.endpoints = identity?.endpoints ?? endpoints
        self.identity = identity
        self.version = version
        self.session = session
    }

    // MARK: transport

    private func send(_ url: URL, body: Data, headers: [String: String]) async throws -> (Int, Data) {
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        headers.forEach { req.setValue($0.value, forHTTPHeaderField: $0.key) }
        req.httpBody = body
        let (data, resp) = try await session.data(for: req)
        return ((resp as? HTTPURLResponse)?.statusCode ?? 0, data)
    }

    private func postJSON(_ url: URL, _ obj: [String: Any], userAgent: String = LiveWire.userAgentInstaller,
                          extra: [String: String] = [:]) async throws -> (Int, [String: Any], String) {
        var h = ["Content-Type": "application/json", "User-Agent": userAgent]
        extra.forEach { h[$0.key] = $0.value }
        let (status, data) = try await send(url, body: try JSONSerialization.data(withJSONObject: obj), headers: h)
        let text = String(data: data, encoding: .utf8) ?? ""
        let j = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        return (status, j, text)
    }

    private static func challenge(_ j: [String: Any]) -> String? {
        if let s = j["challenge"] as? String { return s }
        if let o = j["challenge"] as? [String: Any] { return (o["challengeType"] ?? o["type"]) as? String }
        return nil
    }

    // MARK: 1–2. auth (B2 session protocol)

    /// b2_create_session — CONFIRMED: requires `clientInfo`, rejects `infoRequested`.
    public func createSession(email: String, deviceName: String = "bzclient",
                              clientType: String = "com/backblaze/backup/win") async throws -> B2Session {
        let (status, j, text) = try await postJSON(endpoints.b2SessionURL.appendingPathComponent("b2api/v1/b2_create_session"), [
            "identity": ["identityType": "accountEmail", "email": email],
            "clientInfo": ["deviceName": deviceName, "clientType": clientType],
        ])
        guard status == 200 else { throw BZError.api("b2_create_session HTTP \(status): \(text)") }
        return B2Session(authToken: j["authToken"] as? String ?? "",
                         apiUrl: (j["apiUrl"] as? String).flatMap(URL.init(string:)) ?? endpoints.b2ApiURL,
                         challenge: Self.challenge(j), isAuthenticated: j["isAuthenticated"] as? Bool ?? false)
    }

    /// b2_present_credentials, once per server-issued challenge (CONFIRMED: password, then sms).
    public func presentCredentials(_ s: B2Session, credentials: [String: Any]) async throws -> B2Session {
        let (status, j, text) = try await postJSON(s.apiUrl.appendingPathComponent("b2api/v1/b2_present_credentials"), [
            "credentials": credentials, "infoRequested": ["accountProfile"], "authToken": s.authToken,
        ])
        guard status == 200 else { throw BZError.api("b2_present_credentials HTTP \(status): \(text)") }
        if let p = j["credentialProblem"], !(p is NSNull) { throw BZError.api("credential problem: \(p)") }
        var out = s
        out.authToken = j["authToken"] as? String ?? s.authToken
        if let u = (j["apiUrl"] as? String).flatMap(URL.init(string:)) { out.apiUrl = u }
        out.challenge = Self.challenge(j)
        out.clientToken = j["clientToken"] as? String ?? s.clientToken
        // A session is authenticated ONLY when the server issued no further challenge. A
        // non-nil clientToken with `isAuthenticated: false` and another challenge means the
        // loop must continue (e.g. password accepted, SMS/TOTP still pending).
        out.isAuthenticated = out.challenge == nil
            && ((j["isAuthenticated"] as? Bool ?? false) || out.clientToken != nil)
        let prof = ((j["info"] as? [String: Any])?["accountProfile"] ?? j["accountProfile"]) as? [String: Any]
        if let prof, let acc = prof["accountId"] as? String {
            out.accountProfile = AccountProfile(accountId: acc, clusterNum: prof["clusterNum"] as? String ?? "000")
        }
        return out
    }

    /// Drive the challenge loop; `answer` is asked for each challenge (password, sms code, …).
    public func signIn(email: String, deviceName: String = "bzclient",
                       answer: (String) async throws -> String) async throws -> B2Session {
        var s = try await createSession(email: email, deviceName: deviceName)
        var rounds = 0
        while !s.isAuthenticated && rounds < 6 {
            rounds += 1
            guard let c = s.challenge else { throw BZError.api("no challenge and not authenticated") }
            if c == "sms" {
                s = try await presentCredentials(s, credentials: ["credentialsType": "sms", "resendCode": true])
                if s.isAuthenticated || s.challenge != "sms" { continue }
            }
            let v = try await answer(c)
            s = try await presentCredentials(s, credentials: c == "password"
                ? ["credentialsType": "password", "password": v]
                : ["credentialsType": c, "code": v])
        }
        guard s.isAuthenticated else { throw BZError.api("sign-in did not complete") }
        guard s.accountProfile != nil else { throw BZError.api("accountProfile missing from present_credentials") }
        return s
    }

    // MARK: 3. registration — at_install_time_add_host (NO groupToken)

    /// CONFIRMED: POST ca<cluster>/api2/at_install_time_add_host, `Authorization: <session token>`,
    /// Content-Type x-www-form-urlencoded with a JSON body {accountId, hguid, nqhostHex,
    /// privateKey, version}. The PKCS#1 private-key PEM is escrowed inline (default mode).
    public func registerHost(_ s: B2Session, privateKeyPKCS1PEM: String,
                             hguid: String = LiveWire.generateHguid(), machineId12: String) async throws -> LiveIdentity {
        guard let profile = s.accountProfile else { throw BZError.api("sign in first (no accountProfile)") }
        let eps = LiveEndpoints(b2SessionURL: endpoints.b2SessionURL,
                                caBaseURL: Self.retarget(endpoints.caBaseURL, prefix: "ca", cluster: profile.clusterNum),
                                b2ApiURL: Self.retarget(endpoints.b2ApiURL, prefix: "api", cluster: profile.clusterNum))
        let nq = LiveWire.nqhost(machineId12: machineId12)
        let body: [String: Any] = [
            "accountId": profile.accountId, "hguid": hguid, "nqhostHex": LiveWire.hexASCII(nq),
            "privateKey": privateKeyPKCS1PEM, "version": version,
        ]
        let (status, data) = try await send(eps.caBaseURL.appendingPathComponent("api2/at_install_time_add_host"),
            body: try JSONSerialization.data(withJSONObject: body),
            headers: ["User-Agent": LiveWire.userAgentInstaller, "Authorization": s.authToken,
                      "Content-Type": "application/x-www-form-urlencoded"])
        let j = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        let lic = j["license"] as? [String: Any]
        if status != 200 || (lic?["error"].map { !($0 is NSNull) } ?? false) {
            throw BZError.api("at_install_time_add_host HTTP \(status): \(String(data: data, encoding: .utf8) ?? "")")
        }
        endpoints = eps
        let id = LiveIdentity(accountId: j["accountId"] as? String ?? profile.accountId, clusterNum: profile.clusterNum,
                              hguid: hguid, nqhost: nq, authToken: s.authToken, clientToken: s.clientToken,
                              license: lic?["license"] as? String, endpoints: eps)
        identity = id
        return id
    }

    private static func retarget(_ url: URL, prefix: String, cluster: String) -> URL {
        guard var c = URLComponents(url: url, resolvingAgainstBaseURL: false), let host = c.host,
              host.hasPrefix(prefix), host.dropFirst(prefix.count).prefix(3).allSatisfy(\.isNumber) else { return url }
        c.host = prefix + cluster + host.dropFirst(prefix.count + 3)
        return c.url ?? url
    }

    // MARK: 4. control plane (service)

    private func requireIdentity() throws -> LiveIdentity {
        guard let id = identity else { throw BZError.api("host not registered") }
        return id
    }

    /// Multipart POST to ca<cluster>/<path>; returns the parsed `<response>` attributes.
    public func controlPost(_ path: String, fields: [(String, String)]) async throws -> (Int, [String: String], String) {
        let id = try requireIdentity()
        let mp = LiveWire.multipart(fields: fields)
        let (status, data) = try await send(id.endpoints.caBaseURL.appendingPathComponent(path), body: mp.body,
            headers: ["User-Agent": LiveWire.userAgentAgent, "Content-Type": mp.contentType, "Authorization": id.authToken])
        let text = String(data: data, encoding: .utf8) ?? ""
        return (status, LiveWire.xmlAttributes(text), text)
    }

    private func commonFields(_ id: LiveIdentity, bzchk: String, session: HostSession? = nil) -> [(String, String)] {
        var f = [("hguid", id.hguid), ("version", version), ("cluster_num", id.clusterNum), ("bzchk", bzchk)]
        if let session { f.append(("bz_auth_token", session.bzAuthToken)) }
        return f
    }

    /// sync_host_info → mints bz_auth_token + bz_upload_url + bz_cvt. Field names + values match
    /// packages/protocol-ts/src/production.ts, verified against prod (f3722ca): `bzchk` is the constant
    /// "1234" (no user secret), the flag fields are the strings "false", and ibs_code is "none".
    /// A registered hguid refreshes a write-capable bz_auth_token with no 2FA.
    public func syncHostInfo(bzchk: String = "1234", ibsCode: String = "none", tryToUseLicense: Bool = false) async throws -> HostSession {
        let id = try requireIdentity()
        let (status, a, text) = try await controlPost("api/sync_host_info", fields: commonFields(id, bzchk: bzchk) + [
            ("is_speed_test", "false"), ("recommend_server_skip_write", "false"), ("ibs_code", ibsCode),
            ("nqhost_hex", LiveWire.hexASCII(id.nqhost)), ("nqhost_dirty", "false"),
            ("try_to_use_license", tryToUseLicense ? "true" : "false"),
        ])
        guard status == 200, a["result"] == "true", let tok = a["bz_auth_token"], let url = a["bz_upload_url"] else {
            throw BZError.api("sync_host_info failed (\(status)): \(a["reason"] ?? String(text.prefix(200)))")
        }
        return HostSession(bzAuthToken: tok, bzUploadURL: url, bzCvt: a["bz_cvt"] ?? "",
                           licenseStatus: a["bzlicense_status"] ?? "", attributes: a)
    }

    /// get_b1_upload_urls {hguid, numberOfUrlsNeeded, authToken} → rotating pod targets (CONFIRMED).
    public func getUploadTargets(_ hs: HostSession, count: Int = 4) async throws -> [UploadTarget] {
        let id = try requireIdentity()
        let (status, j, text) = try await postJSON(id.endpoints.b2ApiURL.appendingPathComponent("api2/get_b1_upload_urls"),
            ["hguid": id.hguid, "numberOfUrlsNeeded": count, "authToken": hs.bzAuthToken], userAgent: LiveWire.userAgentAgent)
        guard status == 200, let arr = j["uploadTargets"] as? [[String: Any]] else {
            throw BZError.api("get_b1_upload_urls HTTP \(status): \(text)")
        }
        return arr.compactMap { d in (d["cvt"] as? String).flatMap { c in (d["url"] as? String).map { UploadTarget(cvt: c, url: $0) } } }
    }

    /// host_testimony — liveness heartbeat (multipart; result="true").
    public func hostTestimony(_ hs: HostSession, bzchk: String = "") async throws -> Bool {
        let id = try requireIdentity()
        return try await controlPost("api/host_testimony", fields: commonFields(id, bzchk: bzchk, session: hs)).1["result"] == "true"
    }

    /// bz_comb_inventory {accountId, hguid} on api<cluster> (CONFIRMED; 500 if accountId empty).
    public func combInventory() async throws -> (Int, String) {
        let id = try requireIdentity()
        let (status, _, text) = try await postJSON(id.endpoints.b2ApiURL.appendingPathComponent("api/bz_comb_inventory"),
            ["accountId": id.accountId, "hguid": id.hguid], userAgent: LiveWire.userAgentAgent)
        return (status, text)
    }

    // MARK: 5. upload

    /// POST <pod>/api/upload_batch_of_files. CONFIRMED: Content-Type text/xml (sic), `Authorization:
    /// <bz_auth_token>`, reply `<response result="true" reason="none"/>`. Tries targets in order
    /// (primary → fallback). The batch fguid embeds the target's cvt, so the body is built per target.
    public func uploadBatchOfFiles(_ hs: HostSession, targets: [UploadTarget],
                                   body: (UploadTarget) throws -> Data) async throws -> UploadTarget {
        var errors: [String] = []
        for t in targets {
            guard let base = URL(string: t.url) else { errors.append("\(t.url): bad url"); continue }
            do {
                let (status, data) = try await send(base.appendingPathComponent("api/upload_batch_of_files"), body: try body(t),
                    headers: ["User-Agent": LiveWire.userAgentAgent, "Content-Type": "text/xml", "Authorization": hs.bzAuthToken])
                let text = String(data: data, encoding: .utf8) ?? ""
                let a = LiveWire.xmlAttributes(text)
                if status == 200 && a["result"] == "true" { return t }
                errors.append("\(t.url): HTTP \(status) \(a["reason"] ?? String(text.prefix(120)))")
            } catch {
                errors.append("\(t.url): \(error)")
            }
        }
        throw BZError.api("upload_batch_of_files failed on all \(targets.count) targets: \(errors.joined(separator: "; "))")
    }
}
