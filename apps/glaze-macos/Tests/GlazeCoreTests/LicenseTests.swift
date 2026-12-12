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

    #if GLAZE_TEST_LICENSES
    // The override exists only in test builds (debug, or GLAZE_TEST_LICENSES=1); the release
    // build without it is checked by `strings` (docs/approach/licensing.md).
    func testTestServerOnlyForLocalhostAndStaging() {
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
        // Staging: https only, exactly my.staging.psss.app, with its key built in.
        XCTAssertEqual(url("https://my.staging.psss.app")?.absoluteString, "https://my.staging.psss.app")
        XCTAssertNil(url("http://my.staging.psss.app"))
        XCTAssertNil(url("https://my.staging.psss.app.example.com"))
        XCTAssertNil(url("https://evil.my.staging.psss.app"))
        XCTAssertNil(url("https://my.staging.psss.app:8443"))
        XCTAssertEqual(LicenseLocalServer.keys(defaults: empty, environment: ["GLAZE_LICENSE_URL": "https://my.staging.psss.app"]), LicenseLocalServer.stagingKeys)
        XCTAssertEqual(LicenseLocalServer.keys(defaults: empty, environment: ["GLAZE_LICENSE_URL": "http://localhost:8787"]), [:], "the staging key is only for staging")
    }
    #endif

    func testStatusStringsForSupporterAndEnded() {
        let p = LicensePayload(kid: "k", lid: "l", plan: "family", products: ["backups"], seats: 6, to: "The Bērziņš family", iat: 1, pt: "2027-12-20")
        XCTAssertEqual(Strings.licenseStatusDetail(.supporter(p)), "Family · The Bērziņš family")
        XCTAssertEqual(Strings.licenseStatusDetail(.ended(p)), "It ran until 20 December 2027. Renewing removes the Unregistered note again.")
        XCTAssertEqual(Strings.licenseLinkReplaceNote, "From the license link you opened. Add it to replace the current license?")
        XCTAssertEqual(Strings.licenseAddedFromLink, "License added from the link you opened.")
        XCTAssertEqual(Strings.licenseUpToDate("2027-12-20"), "Up to date. Paid through 20 December 2027.")
        XCTAssertEqual(Strings.licenseRenewed("2028-12-20"), "License renewed through 20 December 2028.")
        // plan and name are optional in a token
        XCTAssertEqual(Strings.licenseStatusDetail(.supporter(LicensePayload(kid: "k", lid: "l", products: ["*"], pt: "2027-12-20"))),
                       "Thank you for supporting Glaze.")
        XCTAssertEqual(Strings.licenseStatusDetail(.supporter(LicensePayload(kid: "k", lid: "l", products: ["*"], to: "Jane", pt: "2027-12-20"))),
                       "Jane")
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

    func mint(products: [String] = ["backups"], pt: String = "2027-12-20", to: String = "Jane Doe", lid: String = "01J", iat: Int = 1, key: Curve25519.Signing.PrivateKey? = nil) -> String {
        let json = #"{"v":1,"kid":"test","lid":"\#(lid)","plan":"personal","products":\#(try! String(data: JSONEncoder().encode(products), encoding: .utf8)!),"seats":1,"to":"\#(to)","iat":\#(iat),"pt":"\#(pt)"}"#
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

    func testReceiveIgnoresOtherURLs() {
        let c = controller()
        let t = mint()
        XCTAssertFalse(c.receive(url: URL(string: "https://example.com/license?token=\(t)")!))
        XCTAssertFalse(c.receive(url: URL(string: "glaze://other?token=\(t)")!))
        XCTAssertNil(c.pendingLink)
        XCTAssertNil(storage.token)
    }

    func testLinkIsAddedAtOnceWhenNothingIsStored() {
        let c = controller()
        let t = mint()
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(t)")!))
        XCTAssertEqual(storage.token, t)
        XCTAssertEqual(stateName(c.state), "supporter")
        XCTAssertEqual(c.lastResult, Strings.licenseAddedFromLink)
        XCTAssertNil(c.lastError)
        XCTAssertNil(c.pendingLink, "nothing waits for a yes")
        XCTAssertNil(c.pendingToken)
        XCTAssertEqual(c.focusRequests, 1)
        XCTAssertTrue(c.consumeFocus())
        XCTAssertFalse(c.consumeFocus())
    }

    func testLinkReplacesAStoredLicenseThatDoesNotCount() throws {
        for stored in [mint(products: ["passwords"]), mint(key: other)] {
            let c = controller(token: stored)
            c.start()
            XCTAssertTrue(c.state.showsMarking)
            XCTAssertFalse({ if case .ended = c.state { return true } else { return false } }())
            let t = mint(pt: "2028-12-20")
            XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(t)")!))
            XCTAssertEqual(storage.token, t)
            XCTAssertEqual(c.state.payload?.pt, "2028-12-20")
            XCTAssertEqual(c.lastResult, Strings.licenseAddedFromLink)
            XCTAssertNil(c.pendingToken)
        }
    }

    func testLinkAsksBeforeReplacingASupporterOrEndedLicense() throws {
        for storedPt in ["2027-12-20", "2026-01-01"] {   // supporter, then ended (clock is 2027-12-10)
            let stored = mint(pt: storedPt)
            let c = controller(token: stored)
            c.start()
            let t = mint(pt: "2028-12-20", to: "Someone Else", lid: "02K")
            XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(t)")!))
            XCTAssertEqual(storage.token, stored, "nothing is replaced before the person agrees")
            XCTAssertEqual(c.token, stored)
            XCTAssertEqual(c.pendingToken, t)
            XCTAssertEqual(c.pendingLink?.payload?.to, "Someone Else")
            XCTAssertNil(c.lastResult)
            XCTAssertTrue(c.consumeFocus())
            c.dismissPendingLink()
            XCTAssertNil(c.pendingToken)
            XCTAssertNil(c.pendingLink)
            // The pane then offers Add License, which is the same `enter` as typing it.
            try c.enter(t)
            XCTAssertEqual(storage.token, t)
        }
    }

    func testLinkWithTheStoredTokenNeedsNoQuestion() {
        let t = mint()
        let c = controller(token: t)
        c.start()
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(t)")!))
        XCTAssertNil(c.pendingToken)
        XCTAssertEqual(storage.token, t)
    }

    func testLinkWithAFreshCopyOfTheSameLicenseNeedsNoQuestion() {
        // Each visit to the thanks page signs a new copy: same license id, new issue time.
        let stored = mint(iat: 1)
        let c = controller(token: stored)
        c.start()
        let copy = mint(iat: 2)
        XCTAssertNotEqual(copy, stored)
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(copy)")!))
        XCTAssertNil(c.pendingToken)
        XCTAssertEqual(storage.token, copy)
        XCTAssertEqual(c.lastResult, Strings.licenseAddedFromLink)
        // An older copy (paid through an earlier day) still asks.
        let older = mint(pt: "2027-12-15", iat: 3)
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(older)")!))
        XCTAssertEqual(c.pendingToken, older)
        XCTAssertEqual(storage.token, copy)
    }

    func testLinkThatCantBeAddedKeepsItsReason() {
        let c = controller()
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license")!))
        XCTAssertEqual(c.pendingLink, .invalid(.malformed))
        XCTAssertEqual(c.pendingToken, "")
        c.dismissPendingLink()
        XCTAssertNil(c.pendingLink)
        // bad signature: unreadable, so nothing is stored and the reason is shown
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(mint(key: other))")!))
        XCTAssertEqual(c.pendingLink, .invalid(.badSignature))
        // a good license for another app is not added either
        let passwords = mint(products: ["passwords"])
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(passwords)")!))
        XCTAssertEqual(c.pendingToken, passwords)
        XCTAssertEqual(c.pendingLink?.payload?.covers("passwords"), true)
        XCTAssertNil(storage.token)
        XCTAssertNil(c.lastResult)
        XCTAssertEqual(c.state, .unregistered)
    }

    func testLinkThatCantBeSavedSaysSo() {
        let c = controller()
        storage.failSaves = true
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(mint())")!))
        XCTAssertEqual(c.lastError, Strings.licenseEntryError(.cantSave))
        XCTAssertNil(c.lastResult)
        XCTAssertEqual(c.state, .unregistered)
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
        _ = try? c.enter(mint(pt: "2028-12-12"))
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

    func testRefreshAcceptsOnlyTheSameLicenseNotPaidEarlier() async throws {
        let old = mint(pt: "2027-12-12", lid: "01A")
        let c = controller()
        try c.enter(old)
        let rejected = [
            mint(pt: "2028-12-12", lid: "01B"),   // another license
            mint(pt: "2027-12-11", lid: "01A"),   // paid through earlier
        ]
        for bad in rejected {
            refresher.result = .success(bad)
            defaults.removeObject(forKey: LicenseController.lastAttemptKey)
            await c.checkNow()
            XCTAssertEqual(c.token, old)
            XCTAssertEqual(storage.token, old)
            XCTAssertNotNil(c.lastError)
        }
        // Same lid and the same pt: a re-signed copy is fine.
        let same = mint(pt: "2027-12-12", lid: "01A", iat: 2)
        refresher.result = .success(same)
        await c.checkNow()
        XCTAssertEqual(c.token, same)
        let later = mint(pt: "2028-12-12", lid: "01A")
        refresher.result = .success(later)
        await c.checkNow()
        XCTAssertEqual(c.token, later)
        XCTAssertEqual(storage.token, later)
    }

    func testVerifierRejectsBOMHugeIntegersAndImpossibleDays() {
        func sign(_ json: String) -> String {
            let payload = Data(json.utf8)
            return "PSS1" + Base58.encode(payload + (try! signer.signature(for: Data("PSS1".utf8) + payload)))
        }
        let base = #"{"v":1,"kid":"test","lid":"x","products":["backups"],"pt":"2027-12-12"}"#
        XCTAssertNotNil(verifier.verify(sign(base)).payload)
        XCTAssertEqual(verifier.verify(sign("\u{FEFF}" + base)), .invalid(.malformed))
        XCTAssertEqual(verifier.verify(sign(#"{"v":1,"kid":"test","lid":"x","products":["backups"],"seats":9007199254740993,"pt":"2027-12-12"}"#)), .invalid(.malformed))
        XCTAssertEqual(verifier.verify(sign(#"{"v":1,"kid":"test","lid":"x","products":["backups"],"iat":-1,"pt":"2027-12-12"}"#)), .invalid(.malformed))
        for day in ["2027-13-45", "2027-02-30", "2027-02-29", "2027-12-00"] {
            XCTAssertEqual(verifier.verify(sign(base.replacingOccurrences(of: "2027-12-12", with: day))), .invalid(.malformed), day)
        }
        XCTAssertNotNil(verifier.verify(sign(base.replacingOccurrences(of: "2027-12-12", with: "2028-02-29"))).payload)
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

    func testCheckNowSaysWhatHappened() async throws {
        let c = controller()
        try c.enter(mint(pt: "2028-12-12"))   // not due: checkNow ignores the schedule
        let before = c.state

        // network trouble
        refresher.result = .failure(URLError(.timedOut))
        await c.checkNow()
        XCTAssertEqual(refresher.calls.count, 1)
        XCTAssertEqual(c.lastError, Strings.licenseCheckFailed)
        XCTAssertNil(c.lastResult)
        XCTAssertEqual(c.state, before)

        // nothing newer (204): a line says so, with the date
        refresher.result = .success(nil)
        await c.checkNow()
        XCTAssertNil(c.lastError)
        XCTAssertEqual(c.lastResult, "Up to date. Paid through 12 December 2028.")
        XCTAssertEqual(c.state, before)

        // a newer token: the state moves and the line says so
        refresher.result = .success(mint(pt: "2029-12-12"))
        await c.checkNow()
        XCTAssertEqual(c.state.payload?.pt, "2029-12-12")
        XCTAssertEqual(c.lastResult, "License renewed through 12 December 2029.")
        XCTAssertNil(c.lastError)

        // the same token again counts as up to date
        refresher.result = .success(c.token)
        await c.checkNow()
        XCTAssertEqual(c.lastResult, "Up to date. Paid through 12 December 2029.")
    }

    func testCheckNowTellsRejectionFromNoConnection() async throws {
        let c = controller()
        try c.enter(mint(pt: "2028-12-12"))
        for code in [400, 404] {
            refresher.result = .failure(LicenseRefreshError.http(code))
            await c.checkNow()
            XCTAssertEqual(c.lastError, Strings.licenseCheckRejected, "HTTP \(code)")
            XCTAssertEqual(Strings.licenseCheckRejected, "The license server doesn’t know this license. Your license is unchanged.")
            XCTAssertNil(c.lastResult)
        }
        for failure in [LicenseRefreshError.http(500), .http(503), .http(429), .http(408), .badResponse] {
            refresher.result = .failure(failure)
            await c.checkNow()
            XCTAssertEqual(c.lastError, Strings.licenseCheckFailed, "\(failure)")
        }
        XCTAssertTrue(LicenseRefreshError.http(404).isRejection)
        XCTAssertFalse(LicenseRefreshError.http(500).isRejection)
        XCTAssertFalse(LicenseRefreshError.badResponse.isRejection)
        // an answer that can't be used is its own message, and the license stays
        refresher.result = .success(mint(pt: "2029-12-12", key: other))
        await c.checkNow()
        XCTAssertEqual(c.lastError, Strings.licenseCheckUnusable)
        XCTAssertEqual(c.state.payload?.pt, "2028-12-12")
        // the next action clears what the last one said
        c.remove()
        XCTAssertNil(c.lastError)
        XCTAssertNil(c.lastResult)
    }

    func testBackgroundRefreshStaysQuietEvenWhenItSucceeds() async throws {
        let c = controller()
        try c.enter(mint(pt: "2027-12-12"))
        refresher.result = .success(mint(pt: "2028-12-12"))
        await c.refreshIfDue()
        XCTAssertEqual(c.state.payload?.pt, "2028-12-12")
        XCTAssertNil(c.lastResult)
        XCTAssertNil(c.lastError)
    }

    func testEnteringClearsThePreviousResult() throws {
        let c = controller()
        XCTAssertTrue(c.receive(url: URL(string: "glaze://license?token=\(mint())")!))
        XCTAssertNotNil(c.lastResult)
        try c.enter(mint(pt: "2028-12-20"))
        XCTAssertNil(c.lastResult)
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

private extension URLRequest {
    /// URLSession hands a request body to a URLProtocol as a stream.
    func bodyStreamData() -> Data {
        if let httpBody { return httpBody }
        guard let stream = httpBodyStream else { return Data() }
        stream.open(); defer { stream.close() }
        var data = Data(); var buffer = [UInt8](repeating: 0, count: 1024)
        while stream.hasBytesAvailable {
            let n = stream.read(&buffer, maxLength: buffer.count)
            if n <= 0 { break }
            data.append(buffer, count: n)
        }
        return data
    }
}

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

    func testBodyCarriesTokenAndSortedKeyIDs() async throws {
        var body: [String: Any]?
        StubProtocol.handler = { req in
            body = (try? JSONSerialization.jsonObject(with: req.bodyStreamData())) as? [String: Any]
            return (204, Data())
        }
        _ = try await HTTPLicenseRefresher(session: session(), kids: ["staging", "2027a", "2026a"]).refresh("PSS1abc")
        XCTAssertEqual(body?["token"] as? String, "PSS1abc")
        XCTAssertEqual(body?["kids"] as? [String], ["2026a", "2027a", "staging"])
        XCTAssertEqual(body?.keys.sorted(), ["kids", "token"])
        // The default is the production verifier's key ids.
        XCTAssertEqual(LicenseVerifier(publicKeys: ["b": "x", "a": "y"]).keyIDs, ["a", "b"])
    }
}

private extension Data {
    init(hex: String) {
        var d = Data(); var i = hex.startIndex
        while i < hex.endIndex { let j = hex.index(i, offsetBy: 2); d.append(UInt8(hex[i..<j], radix: 16)!); i = j }
        self = d
    }
}

final class LicensePaidThroughTests: XCTestCase {
    private func text(on day: String) -> String {
        // Late in the UTC day, so a local time zone can't shift the count.
        Strings.licensePaidThrough("2027-12-20", now: LicenseDay.date(from: day)!.addingTimeInterval(23 * 3600))
    }

    func testCountsMonthsThenDaysAndTheGracePeriod() {
        XCTAssertEqual(text(on: "2026-12-08"), "20 December 2027 · 12 months left")
        XCTAssertEqual(text(on: "2027-10-20"), "20 December 2027 · 2 months left")
        XCTAssertEqual(text(on: "2027-10-21"), "20 December 2027 · 60 days left")
        XCTAssertEqual(text(on: "2027-12-19"), "20 December 2027 · 1 day left")
        XCTAssertEqual(text(on: "2027-12-20"), "20 December 2027 · ends today")
        XCTAssertEqual(text(on: "2027-12-21"), "20 December 2027 · yesterday")
        XCTAssertEqual(text(on: "2028-01-01"), "20 December 2027 · 12 days ago")
    }
}
