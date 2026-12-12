import XCTest
import CryptoKit
@testable import GlazeCore

/// The shared vectors, the same ones the license server's verifier runs.
private struct Vectors: Decodable {
    struct TokenCase: Decodable {
        struct Expect: Decodable { var ok: Bool; var reason: String?; var payload: LicensePayload? }
        var name: String; var token: String; var expect: Expect
    }
    struct StateCase: Decodable { var name: String; var token: String?; var product: String; var today: String; var state: String }
    var public_keys: [String: String]
    var test_seeds_hex: [String: String]
    var grace_days: Int
    var tokens: [TokenCase]
    var states: [StateCase]

    static func load(file: StaticString = #filePath) throws -> Vectors {
        var dir = URL(fileURLWithPath: "\(file)").deletingLastPathComponent()
        while !FileManager.default.fileExists(atPath: dir.appendingPathComponent("conformance/license/v1.json").path) {
            let parent = dir.deletingLastPathComponent()
            if parent == dir { throw CocoaError(.fileNoSuchFile) }
            dir = parent
        }
        return try JSONDecoder().decode(Vectors.self, from: Data(contentsOf: dir.appendingPathComponent("conformance/license/v1.json")))
    }
}

private func day(_ s: String, hour: Int = 12) -> Date { LicenseDay.date(from: s)!.addingTimeInterval(Double(hour) * 3600) }

private func stateName(_ s: LicenseState) -> String {
    switch s {
    case .unregistered: return "unregistered"
    case .supporter: return "supporter"
    case .ended: return "ended"
    case .otherApp: return "other_app"
    case .notValid: return "not_valid"
    }
}

final class LicenseVectorTests: XCTestCase {
    func testTokenVectors() throws {
        let vectors = try Vectors.load()
        let verifier = LicenseVerifier(publicKeys: vectors.public_keys)
        XCTAssertFalse(vectors.tokens.isEmpty)
        for c in vectors.tokens {
            let result = verifier.verify(c.token)
            if c.expect.ok {
                XCTAssertEqual(result, .valid(c.expect.payload!), c.name)
            } else {
                XCTAssertEqual(result, .invalid(LicenseFailure(rawValue: c.expect.reason!)!), c.name)
            }
        }
    }

    func testStateVectors() throws {
        let vectors = try Vectors.load()
        let verifier = LicenseVerifier(publicKeys: vectors.public_keys)
        XCTAssertEqual(vectors.grace_days, LicenseState.graceDays)
        XCTAssertFalse(vectors.states.isEmpty)
        for c in vectors.states {
            let state = LicenseState.of(c.token.map(verifier.verify), product: c.product, today: day(c.today))
            XCTAssertEqual(stateName(state), c.state, c.name)
            XCTAssertEqual(state.showsMarking, c.state != "supporter", c.name)
        }
    }

    func testProductionTableHoldsNoTestKey() throws {
        let vectors = try Vectors.load()
        for key in vectors.public_keys.values { XCTAssertFalse(LicenseVerifier.productionKeys.values.contains(key)) }
    }

    func testPayloadHelpers() {
        let p = LicensePayload(kid: "k", lid: "l", plan: "family", products: ["*"], seats: 6, to: "T", iat: 1, pt: "2027-12-20")
        XCTAssertTrue(p.covers("anything"))
        XCTAssertEqual(p.paidThrough, LicenseDay.date(from: "2027-12-20"))
        XCTAssertEqual(p.paidThrough?.timeIntervalSince1970, 1_829_260_800)
        XCTAssertFalse(LicensePayload(kid: "k", lid: "l", plan: "p", products: ["backups"], seats: 1, to: "T", iat: 1, pt: "2027-12-20").covers("passwords"))
    }

    func testLinksAndWording() {
        XCTAssertEqual(LicenseLinks.buy("family").absoluteString, "https://my.psss.app/buy/family")
        XCTAssertEqual(LicenseLinks.refresh.absoluteString, "https://my.psss.app/v1/refresh")
        XCTAssertEqual(LicenseLinks.manage.absoluteString, "https://my.psss.app/manage")
        XCTAssertEqual(LicenseLinks.recover.absoluteString, "https://my.psss.app/recover")
    }

    func testLocalServerOnlyForLocalhost() {
        let empty = UserDefaults(suiteName: "LicenseLocal-\(UUID().uuidString)")!
        func url(_ v: String) -> URL? { LicenseLocalServer.url(defaults: empty, environment: ["GLAZE_LICENSE_URL": v]) }
        XCTAssertEqual(url("http://my.psss.localhost:8787")?.absoluteString, "http://my.psss.localhost:8787")
        XCTAssertNotNil(url("http://localhost:8787"))
        XCTAssertNil(url("https://my.psss.app"))
        XCTAssertNil(url("https://evil.localhost.example.com"))
        XCTAssertNil(url("file:///tmp/x.localhost"))
        XCTAssertNil(LicenseLocalServer.url(defaults: empty, environment: [:]))
        let keys = #"{"dev":"abc"}"#
        XCTAssertEqual(LicenseLocalServer.keys(defaults: empty, environment: ["GLAZE_LICENSE_URL": "http://my.psss.localhost:8787", "GLAZE_LICENSE_KEYS": keys]), ["dev": "abc"])
        XCTAssertEqual(LicenseLocalServer.keys(defaults: empty, environment: ["GLAZE_LICENSE_KEYS": keys]), [:], "keys need the local server")
        let p = LicensePayload(kid: "k", lid: "l", plan: "family", products: ["backups"], seats: 6, to: "The Bērziņš family", iat: 1, pt: "2027-12-20")
        XCTAssertEqual(Strings.licenseStatusDetail(.supporter(p)), "Family, through 20 December 2027 · The Bērziņš family")
        XCTAssertEqual(Strings.licenseStatusDetail(.ended(p)), "It ran until 20 December 2027. Renewing removes the Unregistered note again.")
        XCTAssertEqual(Strings.licenseLinkFilledNote, "From the license link you opened. Add it to Glaze?")
        XCTAssertEqual(Strings.licenseStatusTitle(.otherApp(p)), "This license is for another app")
        XCTAssertEqual(Strings.licenseMenuItem, "Unregistered · Support Glaze…")
    }
}

// MARK: Policy

final class LicenseRefreshPolicyTests: XCTestCase {
    let p = LicensePayload(kid: "k", lid: "l", plan: "personal", products: ["backups"], seats: 1, to: "T", iat: 1, pt: "2027-12-20")

    func testWindowBoundaries() {
        XCTAssertFalse(LicenseRefreshPolicy.isDue(p, now: day("2027-12-05"), lastAttempt: nil))   // pt - 15
        XCTAssertTrue(LicenseRefreshPolicy.isDue(p, now: day("2027-12-06"), lastAttempt: nil))    // pt - 14
        XCTAssertTrue(LicenseRefreshPolicy.isDue(p, now: day("2027-12-20"), lastAttempt: nil))
        XCTAssertTrue(LicenseRefreshPolicy.isDue(p, now: day("2028-03-19", hour: 23), lastAttempt: nil)) // pt + 90
        XCTAssertFalse(LicenseRefreshPolicy.isDue(p, now: day("2028-03-20", hour: 0), lastAttempt: nil)) // pt + 91
    }

    func testOncePerDay() {
        let now = day("2027-12-20")
        XCTAssertFalse(LicenseRefreshPolicy.isDue(p, now: now, lastAttempt: now.addingTimeInterval(-23 * 3600)))
        XCTAssertTrue(LicenseRefreshPolicy.isDue(p, now: now, lastAttempt: now.addingTimeInterval(-25 * 3600)))
    }
}

// MARK: Controller

final class FakeRefresher: LicenseRefreshing, @unchecked Sendable {
    var result: Result<String?, Error> = .success(nil)
    var calls: [String] = []
    func refresh(_ token: String) async throws -> String? {
        calls.append(token)
        return try result.get()
    }
}

@MainActor
final class LicenseControllerTests: XCTestCase {
    var signer: Curve25519.Signing.PrivateKey!
    var other: Curve25519.Signing.PrivateKey!
    var verifier: LicenseVerifier!
    var storage = MemoryLicenseStorage()
    var refresher = FakeRefresher()
    var defaults: UserDefaults!
    var clock = day("2027-12-10")

    override func setUpWithError() throws {
        let vectors = try Vectors.load()
        signer = try Curve25519.Signing.PrivateKey(rawRepresentation: Data(hex: vectors.test_seeds_hex["test"]!))
        other = try Curve25519.Signing.PrivateKey(rawRepresentation: Data(hex: vectors.test_seeds_hex["other"]!))
        verifier = LicenseVerifier(publicKeys: vectors.public_keys)
        defaults = UserDefaults(suiteName: "LicenseTests-\(UUID().uuidString)")!
    }

    func mint(products: [String] = ["backups"], pt: String = "2027-12-20", to: String = "Jane Doe", key: Curve25519.Signing.PrivateKey? = nil) -> String {
        let json = #"{"v":1,"kid":"test","lid":"01J","plan":"personal","products":\#(try! String(data: JSONEncoder().encode(products), encoding: .utf8)!),"seats":1,"to":"\#(to)","iat":1,"pt":"\#(pt)"}"#
        let payload = Data(json.utf8)
        let sig = try! (key ?? signer).signature(for: Data("PSS1".utf8) + payload)
        return "PSS1" + Base58.encode(payload + sig)
    }

    func testTokenWithNewlineInTheMiddleIsAccepted() {
        let token = mint()
        let half = token.index(token.startIndex, offsetBy: token.count / 2)
        let broken = String(token[..<half]) + "\r\n " + String(token[half...])
        XCTAssertEqual(verifier.verify(broken), verifier.verify(token))
        XCTAssertNotNil(verifier.verify(broken).payload)
        XCTAssertNotNil(verifier.verify("\u{00A0}" + token + "\u{2028}").payload)
    }

    func testBase58() {
        XCTAssertEqual(Base58.encode(Data([0, 0, 1])), "112")
        XCTAssertEqual(Base58.encode(Data("Hello World!".utf8)), "2NEpo7TZRRrLZSi2U")
        for bytes in [[], [0], [0, 0, 1], [255, 0, 255]] as [[UInt8]] {
            XCTAssertEqual(Base58.decode(Base58.encode(Data(bytes))), Data(bytes))
        }
        for bad in ["0", "O", "I", "l", "2+2"] { XCTAssertNil(Base58.decode(bad), bad) }
    }

    func controller(token: String? = nil, refresher: LicenseRefreshing? = nil) -> LicenseController {
        storage.token = token
        return LicenseController(verifier: verifier, storage: storage, refresher: refresher ?? self.refresher,
                                 now: { self.clock }, defaults: defaults)
    }

    func testStartLoadsStoredToken() {
        let c = controller(token: mint())
        XCTAssertEqual(c.state, .unregistered)
        c.start()
        guard case .supporter(let p) = c.state else { return XCTFail("\(c.state)") }
        XCTAssertEqual(p.to, "Jane Doe")
        XCTAssertNotNil(c.token)
    }

    func testStateMovesToEndedWithoutRelaunch() async throws {
        let c = controller()
        try c.enter(mint(pt: "2027-12-20"))
        guard case .supporter = c.state else { return XCTFail("\(c.state)") }
        clock = day("2028-01-20") // first day after the 30-day grace
        refresher.result = .success(nil)
        await c.refreshIfDue()
        guard case .ended = c.state else { return XCTFail("\(c.state)") }
    }

    func testFixtureStateNeverChangesOnItsOwn() async {
        let f = LicenseController.fixture(.unregistered, token: mint())
        f.reevaluate()
        await f.refreshIfDue()
        XCTAssertEqual(f.state, .unregistered)
    }

    func testEnterValidStoresTrimmedToken() throws {
        let c = controller()
        let t = mint()
        let state = try c.enter("  \(t)\n")
        XCTAssertEqual(stateName(state), "supporter")
        XCTAssertEqual(storage.token, t)
        XCTAssertEqual(c.token, t)
    }

    func testEnterEndedTokenIsAccepted() throws {
        let c = controller()
        XCTAssertEqual(stateName(try c.enter(mint(pt: "2026-01-01"))), "ended")
        XCTAssertNotNil(storage.token)
    }

    func testEnterRefusesBadTokens() {
        let c = controller()
        XCTAssertThrowsError(try c.enter("nonsense")) { XCTAssertEqual($0 as? LicenseEntryError, .invalid(.malformed)) }
        XCTAssertThrowsError(try c.enter(mint(key: other))) { XCTAssertEqual($0 as? LicenseEntryError, .invalid(.badSignature)) }
        XCTAssertThrowsError(try c.enter(mint(products: ["passwords"]))) {
            guard case .notForThisApp = $0 as? LicenseEntryError else { return XCTFail("\($0)") }
        }
        XCTAssertNil(storage.token)
        XCTAssertEqual(c.state, .unregistered)
    }

    func testEnterAllAppsToken() throws {
        XCTAssertEqual(stateName(try controller().enter(mint(products: ["*"]))), "supporter")
    }

    func testRemove() throws {
        let c = controller()
        try c.enter(mint())
        c.remove()
        XCTAssertEqual(c.state, .unregistered)
        XCTAssertNil(c.token)
        XCTAssertNil(storage.token)
    }

    func testReceiveURL() {
        let c = controller()
        let t = mint()
        XCTAssertFalse(c.receive(url: URL(string: "https://example.com/license?token=\(t)")!))
        XCTAssertFalse(c.receive(url: URL(string: "glaze://other?token=\(t)")!))
        XCTAssertNil(c.pendingLink)
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(t)")!))
        XCTAssertEqual(c.pendingLink?.payload?.to, "Jane Doe")
        XCTAssertEqual(c.focusRequests, 1)
        XCTAssertTrue(c.consumeFocus())
        XCTAssertFalse(c.consumeFocus())
        XCTAssertNil(storage.token, "nothing is stored before the person confirms")
        c.confirmPendingLink()
        XCTAssertNil(c.pendingLink)
        XCTAssertEqual(storage.token, t)
        XCTAssertEqual(stateName(c.state), "supporter")
    }

    func testReceiveBadAndDismiss() {
        let c = controller()
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license")!))
        XCTAssertEqual(c.pendingLink, .invalid(.malformed))
        c.dismissPendingLink()
        XCTAssertNil(c.pendingLink)
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(mint(products: ["passwords"]))")!))
        c.confirmPendingLink()
        XCTAssertNil(storage.token)
        XCTAssertNotNil(c.lastError)
    }

    func testRefreshReplacesToken() async throws {
        let new = mint(pt: "2028-12-12")
        let c = controller()
        try c.enter(mint(pt: "2027-12-12"))
        refresher.result = .success(new)
        await c.refreshIfDue()
        XCTAssertEqual(c.token, new)
        XCTAssertEqual(storage.token, new)
        XCTAssertEqual(c.state.payload?.pt, "2028-12-12")
    }

    func testRefreshThrottle() async throws {
        let c = controller()
        try c.enter(mint(pt: "2027-12-12"))
        await c.refreshIfDue()
        await c.refreshIfDue()
        XCTAssertEqual(refresher.calls.count, 1, "once a day")
        clock = clock.addingTimeInterval(25 * 3600)
        await c.refreshIfDue()
        XCTAssertEqual(refresher.calls.count, 2)
    }

    func testRefreshNotDueFarFromPaidThrough() async {
        let r = FakeRefresher()
        let c = controller(refresher: r)
        try? c.enter(mint(pt: "2028-12-12"))
        await c.refreshIfDue()
        XCTAssertTrue(r.calls.isEmpty)
    }

    func testInvalidRefreshedTokenIsIgnored() async throws {
        let old = mint(pt: "2027-12-12")
        let c = controller()
        try c.enter(old)
        for bad in [mint(pt: "2028-12-12", key: other), "garbage", mint(products: ["passwords"], pt: "2028-12-12")] {
            refresher.result = .success(bad)
            defaults.removeObject(forKey: LicenseController.lastAttemptKey)
            await c.refreshIfDue()
            XCTAssertEqual(c.token, old)
            XCTAssertEqual(storage.token, old)
        }
    }

    func testNetworkErrorKeepsState() async throws {
        let c = controller()
        try c.enter(mint(pt: "2027-12-12"))
        refresher.result = .failure(URLError(.notConnectedToInternet))
        let before = c.state
        await c.refreshIfDue()
        XCTAssertEqual(c.state, before)
        XCTAssertNil(c.lastError, "background refresh stays quiet")
        XCTAssertFalse(c.isChecking)
    }

    func testCheckNow() async throws {
        let c = controller()
        try c.enter(mint(pt: "2028-12-12"))   // not due: checkNow ignores the schedule
        refresher.result = .failure(URLError(.timedOut))
        let before = c.state
        await c.checkNow()
        XCTAssertEqual(refresher.calls.count, 1)
        XCTAssertEqual(c.lastError, Strings.licenseCheckFailed)
        XCTAssertEqual(c.state, before)
        refresher.result = .success(nil)
        await c.checkNow()
        XCTAssertNil(c.lastError)
        XCTAssertEqual(c.state, before)
        refresher.result = .success(mint(pt: "2029-12-12"))
        await c.checkNow()
        XCTAssertEqual(c.state.payload?.pt, "2029-12-12")
    }

    func testCheckNowWithoutTokenDoesNothing() async {
        let c = controller()
        await c.checkNow()
        XCTAssertTrue(refresher.calls.isEmpty)
    }

    func testFixtureAndNone() async {
        XCTAssertFalse(LicenseController.none.isAvailable)
        XCTAssertFalse(LicenseController.none.receive(url: URL(string: "glaze://license?token=x")!))
        let f = LicenseController.fixture(.notValid(.badSignature), token: "x")
        XCTAssertTrue(f.isAvailable)
        f.start()
        await f.checkNow()
        XCTAssertEqual(f.state, .notValid(.badSignature))
        XCTAssertNil(f.lastError)
    }

    func testFileStorage() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("license-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: dir) }
        let s = FileLicenseStorage(directory: dir)
        XCTAssertNil(s.load())
        try s.save("PSS13mJr7AoUXx2Wqd")
        XCTAssertEqual(s.load(), "PSS13mJr7AoUXx2Wqd")
        try s.save(nil)
        XCTAssertNil(s.load())
        try s.save(nil)
    }
}

// MARK: HTTP

final class StubProtocol: URLProtocol {
    nonisolated(unsafe) static var handler: ((URLRequest) -> (Int, Data))?
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        let (status, data) = Self.handler!(request)
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
}

final class HTTPLicenseRefresherTests: XCTestCase {
    func session() -> URLSession {
        let cfg = URLSessionConfiguration.ephemeral
        cfg.protocolClasses = [StubProtocol.self]
        return URLSession(configuration: cfg)
    }

    func testStatuses() async throws {
        let r = HTTPLicenseRefresher(session: session())
        StubProtocol.handler = { _ in (200, Data(#"{"token":"PSS1Qm9ZwK2s"}"#.utf8)) }
        let t = try await r.refresh("old")
        XCTAssertEqual(t, "PSS1Qm9ZwK2s")
        StubProtocol.handler = { _ in (204, Data()) }
        let none = try await r.refresh("old")
        XCTAssertNil(none)
        StubProtocol.handler = { _ in (404, Data()) }
        do { _ = try await r.refresh("old"); XCTFail() } catch { XCTAssertEqual(error as? LicenseRefreshError, .http(404)) }
        StubProtocol.handler = { _ in (200, Data("nope".utf8)) }
        do { _ = try await r.refresh("old"); XCTFail() } catch { XCTAssertEqual(error as? LicenseRefreshError, .badResponse) }
    }

    func testRequestShape() async throws {
        var seen: URLRequest?
        StubProtocol.handler = { req in seen = req; return (204, Data()) }
        _ = try await HTTPLicenseRefresher(session: session()).refresh("PSS13mJr7AoUXx2Wqd")
        XCTAssertEqual(seen?.httpMethod, "POST")
        XCTAssertEqual(seen?.url, LicenseLinks.refresh)
    }
}

private extension Data {
    init(hex: String) {
        var d = Data(); var i = hex.startIndex
        while i < hex.endIndex { let j = hex.index(i, offsetBy: 2); d.append(UInt8(hex[i..<j], radix: 16)!); i = j }
        self = d
    }
}
