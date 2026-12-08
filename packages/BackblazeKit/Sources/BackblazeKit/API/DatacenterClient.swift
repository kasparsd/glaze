import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// HTTP client for the two datacenter tiers. One method per recovered `/api/*`
/// endpoint (architecture map §3). Auth token + host go in `x-bz-*` headers.
public final class DatacenterClient {
    public let endpoints: BZEndpoints
    public var identity: BZIdentity?
    private let session: URLSession

    public init(endpoints: BZEndpoints, identity: BZIdentity? = nil, session: URLSession = .shared) {
        self.endpoints = endpoints
        self.identity = identity
        self.session = session
    }

    // MARK: request helpers

    private func headers(raw: Bool) -> [String: String] {
        var h = [String: String]()
        h["content-type"] = raw ? "application/octet-stream" : "application/json"
        if let id = identity { h["x-bz-auth"] = id.authToken; h["x-bz-host"] = id.hostGuid }
        return h
    }

    private func post(_ base: URL, _ path: String, json: [String: Any]) async throws -> (Int, Data) {
        var req = URLRequest(url: base.appendingPathComponent(path))
        req.httpMethod = "POST"
        headers(raw: false).forEach { req.setValue($0.value, forHTTPHeaderField: $0.key) }
        req.httpBody = try JSONSerialization.data(withJSONObject: json)
        let (data, resp) = try await session.data(for: req)
        return ((resp as? HTTPURLResponse)?.statusCode ?? 0, data)
    }

    private func postRaw(_ base: URL, _ path: String, body: Data) async throws -> (Int, Data) {
        var req = URLRequest(url: base.appendingPathComponent(path))
        req.httpMethod = "POST"
        headers(raw: true).forEach { req.setValue($0.value, forHTTPHeaderField: $0.key) }
        req.httpBody = body
        let (data, resp) = try await session.data(for: req)
        return ((resp as? HTTPURLResponse)?.statusCode ?? 0, data)
    }

    private func decode<T: Decodable>(_ data: Data, _ type: T.Type) throws -> T {
        do { return try JSONDecoder().decode(T.self, from: data) }
        catch { throw BZError.api("decode \(T.self): \(error) — body: \(String(data: data, encoding: .utf8) ?? "<binary>")") }
    }

    // MARK: CA control tier

    /// GET /api/clientversion.xml — returns the raw XML (version gate).
    public func fetchClientVersionXML() async throws -> String {
        let url = endpoints.caBaseURL.appendingPathComponent("api/clientversion.xml")
        let (data, _) = try await session.data(from: url)
        return String(data: data, encoding: .utf8) ?? ""
    }

    /// POST /api/create_account_in_group_and_add_backup_client
    public func createAccount(email: String, region: String, hostname: String,
                              environment: BZEnvironment) async throws -> BZIdentity {
        let (_, data) = try await post(endpoints.caBaseURL,
            "api/create_account_in_group_and_add_backup_client",
            json: ["emailAddress": email, "region": region, "hostname": hostname])
        let r = try decode(data, CreateAccountResponse.self)
        guard r.result == "success", let token = r.bz_v5_auth_token else {
            throw BZError.api("create account failed: \(r.reason ?? "?")")
        }
        let id = BZIdentity(hexAccountId: r.hex_account_id ?? "", authToken: token,
                            hostGuid: r.hostGuid ?? "", region: r.region ?? region, environment: environment)
        self.identity = id
        return id
    }

    /// POST /api/set_pek — register the account RSA public key.
    public func setPEK(publicKeyPEM: String) async throws {
        let (status, data) = try await post(endpoints.caBaseURL, "api/set_pek", json: ["pek": publicKeyPEM])
        guard status == 200, String(data: data, encoding: .utf8)?.contains("success") == true else {
            throw BZError.api("set_pek failed (\(status))")
        }
    }

    /// POST /api/get_fguids — allocate file GUIDs from the authority.
    public func getFguids(count: Int) async throws -> [String] {
        let (_, data) = try await post(endpoints.caBaseURL, "api/get_fguids", json: ["count": count])
        return try decode(data, FguidsResponse.self).fguids
    }

    /// POST /api/sync_host_info — push host profile; returns DC epoch (clock gate).
    @discardableResult
    public func syncHostInfo(name: String, os: String = "mac") async throws -> String {
        let (_, data) = try await post(endpoints.caBaseURL, "api/sync_host_info",
            json: ["hostGuid": identity?.hostGuid ?? "", "name": name, "os": os])
        return String(data: data, encoding: .utf8) ?? ""
    }

    // MARK: B2 storage tier

    /// POST /api/filecheck — backup-state health check, not upload dedup (docs/protocol/spec.md §5).
    /// Reports the client's catalog size; returns true when the server calls the state clean.
    /// Never use a clean answer to skip uploading a file.
    public func fileCheckStateIsClean(numBytesBzcf: Int) async throws -> Bool {
        let (_, data) = try await post(endpoints.b2BaseURL, "api/filecheck",
            json: ["hguid": identity?.hostGuid ?? "", "numbytesbzcf": String(numBytesBzcf)])
        return (String(data: data, encoding: .utf8) ?? "").contains("file_check_is_clean=\"TRUE\"")
    }

    /// POST /api/upload_to_vault — push a bzcomb batch. Returns the per-file result.
    public func uploadToVault(_ bzcomb: Data) async throws -> UploadResponse {
        let (status, data) = try await postRaw(endpoints.b2BaseURL, "api/upload_to_vault", body: bzcomb)
        guard status == 200 else { throw BZError.api("upload_to_vault HTTP \(status)") }
        return try decode(data, UploadResponse.self)
    }

    /// POST /api/bz_comb_inventory — what the DC holds for this host.
    public func combInventory() async throws -> [InventoryItem] {
        let (_, data) = try await post(endpoints.b2BaseURL, "api/bz_comb_inventory",
            json: ["hostGuid": identity?.hostGuid ?? ""])
        return try decode(data, InventoryResponse.self).inventory
    }

    /// POST /api/restoreinfo — list restorable files.
    public func restoreInfo() async throws -> [InventoryItem] {
        let (_, data) = try await post(endpoints.b2BaseURL, "api/restoreinfo",
            json: ["hostGuid": identity?.hostGuid ?? ""])
        return try decode(data, RestoreInfoResponse.self).files
    }

    /// POST /api/myrestore_download — fetch one stored bzff object by fguid.
    public func downloadBzff(fguid: String) async throws -> Data {
        let (status, data) = try await post(endpoints.b2BaseURL, "api/myrestore_download", json: ["fguid": fguid])
        guard status == 200 else { throw BZError.api("myrestore_download HTTP \(status)") }
        return data
    }
}
