import Foundation

// Where the token lives, how it is refreshed, and the controller the interface reads.
// docs/approach/licensing.md, "The apps › macOS".

/// Where the token is kept. A plain text file: a token isn't secret, so no Keychain.
public protocol LicenseStorage: AnyObject {
    func load() -> String?
    /// Saves the token, or removes it when `nil`.
    func save(_ token: String?) throws
}

/// `license.txt` in Glaze's Application Support folder.
public final class FileLicenseStorage: LicenseStorage {
    public let url: URL

    public init(directory: URL? = nil) {
        let dir = directory ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
            .appendingPathComponent("Glaze", isDirectory: true)
        url = dir.appendingPathComponent("license.txt")
    }

    public func load() -> String? {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    public func save(_ token: String?) throws {
        guard let token else {
            if FileManager.default.fileExists(atPath: url.path) { try FileManager.default.removeItem(at: url) }
            return
        }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try (token + "\n").write(to: url, atomically: true, encoding: .utf8)
    }
}

/// In memory, for tests and snapshots.
public final class MemoryLicenseStorage: LicenseStorage {
    public var token: String?
    public var failSaves = false
    public init(token: String? = nil) { self.token = token }
    public func load() -> String? { token }
    public func save(_ token: String?) throws {
        if failSaves { throw CocoaError(.fileWriteUnknown) }
        self.token = token
    }
}

/// Asks the license server for a newer token.
public protocol LicenseRefreshing {
    /// The newer token, or nil when there is nothing newer (HTTP 204). Throws on network and HTTP errors.
    func refresh(_ token: String) async throws -> String?
}

public enum LicenseRefreshError: Error, Equatable {
    case http(Int)
    case badResponse

    /// The server answered and refuses this license: 400 (unreadable) and 404 (unknown license),
    /// like any other 4xx except "try later" (408, 429). Everything else, and every network error,
    /// reads as "couldn't reach the server".
    public var isRejection: Bool {
        guard case .http(let code) = self else { return false }
        return (400...499).contains(code) && code != 408 && code != 429
    }
}

/// `POST /v1/refresh` with the token and `kids`: the sorted key ids this app's verifier trusts,
/// so the server signs a refreshed token with a key the app can read (key rotation,
/// docs/approach/licensing.md).
public struct HTTPLicenseRefresher: LicenseRefreshing {
    private struct Body: Encodable {
        let token: String
        let kids: [String]
    }

    private let session: URLSession
    private let url: URL
    private let kids: [String]

    public init(session: URLSession = .shared, url: URL = LicenseLinks.refresh,
                kids: [String] = LicenseVerifier.production.keyIDs) {
        self.session = session
        self.url = url
        self.kids = kids.sorted()
    }

    public func refresh(_ token: String) async throws -> String? {
        var request = URLRequest(url: url, timeoutInterval: 20)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONEncoder().encode(Body(token: token, kids: kids))
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse else { throw LicenseRefreshError.badResponse }
        switch http.statusCode {
        case 204: return nil
        case 200:
            guard let body = try? JSONDecoder().decode([String: String].self, from: data), let new = body["token"] else {
                throw LicenseRefreshError.badResponse
            }
            return new
        default: throw LicenseRefreshError.http(http.statusCode)
        }
    }
}

public enum LicenseRefreshPolicy {
    /// Refresh runs only when the license is within 14 days of `pt` or past it, up to `pt` + 90
    /// days, and at most once a day. A refresh never changes what is shown unless it succeeds.
    public static func isDue(_ payload: LicensePayload, now: Date, lastAttempt: Date?) -> Bool {
        if let lastAttempt, now.timeIntervalSince(lastAttempt) <= 24 * 3600 { return false }
        guard let from = LicenseDay.adding(-14, to: payload.pt), let to = LicenseDay.adding(90, to: payload.pt) else { return false }
        let today = LicenseDay.string(from: now)
        return today >= from && today <= to
    }
}

/// Why a token wasn't added.
public enum LicenseEntryError: Error, Equatable {
    /// Not a readable token.
    case invalid(LicenseFailure)
    /// A good license that covers other Psss apps only.
    case notForThisApp(LicensePayload)
    /// The token is fine but couldn't be saved.
    case cantSave
}

/// The license as the interface sees it: the state to show, and what people can do about it.
@MainActor
public final class LicenseController: ObservableObject {
    public static let lastAttemptKey = "LicenseLastRefreshAttempt"

    @Published public private(set) var state: LicenseState = .unregistered
    @Published public private(set) var token: String?
    @Published public private(set) var isChecking = false
    /// Short and for people, after a failed Check License or a link that couldn't be added.
    @Published public private(set) var lastError: String?
    /// Short and for people, after Check License or a link worked: "Up to date. Paid through …",
    /// "License renewed through …", "License added from the link you opened." Stays until the next
    /// action. The background refresh never sets it.
    @Published public private(set) var lastResult: String?
    /// A token that arrived through `glaze://license?token=…` and waits for the person to confirm,
    /// because another valid license is stored (or the link can't be added; the pane says why).
    @Published public private(set) var pendingLink: LicenseVerification?
    /// The token behind `pendingLink`.
    @Published public private(set) var pendingToken: String?
    /// Bumped when Settings › License should come to the front.
    @Published public private(set) var focusRequests = 0
    public let isAvailable: Bool
    public let product: String

    private let verifier: LicenseVerifier
    private let storage: LicenseStorage
    private let refresher: LicenseRefreshing?
    private let now: () -> Date
    /// The clock the license is judged by, for what the pane says about the time left.
    public var today: Date { now() }
    private let defaults: UserDefaults
    private var verification: LicenseVerification?
    private var pendingFocus = false
    /// `.none` and fixtures: the state never changes on its own.
    private let isFixed: Bool

    public init(product: String = LicenseProduct.glaze, verifier: LicenseVerifier = .production, storage: LicenseStorage,
                refresher: LicenseRefreshing?, now: @escaping () -> Date = Date.init, defaults: UserDefaults = .standard) {
        self.product = product; self.verifier = verifier; self.storage = storage; self.refresher = refresher
        self.now = now; self.defaults = defaults
        isAvailable = true
        isFixed = false
    }

    private init(fixed state: LicenseState, token: String?, available: Bool, result: String? = nil) {
        product = LicenseProduct.glaze
        verifier = LicenseVerifier(publicKeys: [:])
        storage = MemoryLicenseStorage()
        refresher = nil
        now = Date.init
        defaults = .standard
        isAvailable = available
        isFixed = true
        self.state = state
        self.token = token
        lastResult = result
    }

    /// For views shown without licensing (snapshots, previews).
    public static let none = LicenseController(fixed: .unregistered, token: nil, available: false)

    /// A fixed state: no storage, no network.
    public static func fixture(_ state: LicenseState, token: String? = nil, result: String? = nil) -> LicenseController {
        LicenseController(fixed: state, token: token, available: true, result: result)
    }

    /// Reads the stored token, works out the state, and refreshes in the background if due.
    public func start() {
        guard isAvailable else { return }
        if let stored = storage.load() { apply(stored) }
        Task { await refreshIfDue() }
    }

    /// Checks a token and stores it. Throws for a token that can't be read and for one that doesn't
    /// cover this app, so a wrong paste isn't saved. A good token whose year has ended is accepted:
    /// it still says who supported Glaze.
    @discardableResult
    public func enter(_ text: String) throws -> LicenseState {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let result = verifier.verify(trimmed)
        switch result {
        case .invalid(let failure): throw LicenseEntryError.invalid(failure)
        case .valid(let payload):
            guard payload.covers(product) else { throw LicenseEntryError.notForThisApp(payload) }
        }
        do { try storage.save(trimmed) } catch { throw LicenseEntryError.cantSave }
        lastError = nil
        lastResult = nil
        apply(trimmed)
        return state
    }

    /// Removes the stored license; the app is unregistered again.
    public func remove() {
        try? storage.save(nil)
        token = nil
        verification = nil
        lastError = nil
        lastResult = nil
        state = .unregistered
    }

    /// Check License: asks the server regardless of the schedule. Failure keeps the current state.
    public func checkNow() async {
        guard let token, !isChecking else { return }
        guard refresher != nil else { return }
        isChecking = true
        defer { isChecking = false }
        lastError = nil
        lastResult = nil
        do {
            switch try await refresh(token) {
            case .upToDate: lastResult = state.payload.map { Strings.licenseUpToDate($0.pt) }
            case .renewed: lastResult = state.payload.map { Strings.licenseRenewed($0.pt) }
            case .unusable: lastError = Strings.licenseCheckUnusable
            }
        } catch let error as LicenseRefreshError where error.isRejection {
            lastError = Strings.licenseCheckRejected
        } catch {
            lastError = Strings.licenseCheckFailed
        }
    }

    /// Works the state out again for today. A Mac that stays on for weeks moves from supporter to
    /// ended without a relaunch; the app calls this (through `refreshIfDue`) about once a day.
    public func reevaluate() {
        guard isAvailable, !isFixed, let token else { return }
        apply(token)
    }

    /// The background refresh: only when the policy says so. Never throws and never changes the state on failure.
    /// Re-evaluates the state for today first.
    public func refreshIfDue() async {
        reevaluate()
        guard let token, !isChecking, refresher != nil, let payload = verification?.payload,
              LicenseRefreshPolicy.isDue(payload, now: now(), lastAttempt: lastAttempt) else { return }
        isChecking = true
        defer { isChecking = false }
        _ = try? await refresh(token)
    }

    private var lastAttempt: Date? { defaults.object(forKey: Self.lastAttemptKey) as? Date }

    private enum RefreshOutcome { case upToDate, renewed, unusable }

    private func refresh(_ current: String) async throws -> RefreshOutcome {
        guard let refresher else { return .upToDate }
        defaults.set(now(), forKey: Self.lastAttemptKey)
        guard let newer = try await refresher.refresh(current) else { return .upToDate }
        let trimmed = newer.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed == current { return .upToDate }
        // Accept only the same license (same `lid`), not paid through earlier than the stored one.
        guard case .valid(let payload) = verifier.verify(trimmed), payload.covers(product),
              case .valid(let stored) = verifier.verify(current),
              payload.lid == stored.lid, payload.pt >= stored.pt else { return .unusable }
        try? storage.save(trimmed)
        apply(trimmed)
        return .renewed
    }

    private func apply(_ stored: String) {
        token = stored
        let result = verifier.verify(stored)
        verification = result
        state = LicenseState.of(result, product: product, today: now())
    }

    // MARK: glaze://license

    /// Handles `glaze://license?token=…`. Returns false for any other URL.
    ///
    /// A valid token for this app is added at once when nothing is stored, or what is stored isn't a
    /// current license for this app (unreadable, for another app, or not there): `lastResult` says
    /// so. When a supporter license or an ended one is stored under another token, nothing is
    /// replaced until the person confirms: the token waits in `pendingToken` for the pane to put
    /// in the field. A token that can't be read or isn't for this app waits there too, so the pane
    /// can say why.
    @discardableResult
    public func receive(url: URL) -> Bool {
        guard isAvailable, url.scheme?.lowercased() == "glaze", url.host?.lowercased() == "license" else { return false }
        let value = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "token" }?.value
        let text = (value ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let result = verifier.verify(text)
        lastError = nil
        lastResult = nil
        clearPending()
        if case .valid(let payload) = result, payload.covers(product), replacesWithoutAsking(text, payload) {
            do {
                try enter(text)
                lastResult = Strings.licenseAddedFromLink
            } catch let error as LicenseEntryError {
                lastError = Strings.licenseEntryError(error)
            } catch {}
        } else {
            pendingToken = text
            pendingLink = result
        }
        requestFocus()
        return true
    }

    /// Whether a link's token may be stored without asking: nothing stored that counts, or the same
    /// license (same id) paid through the same day or later. Every visit to the thanks page signs a
    /// fresh copy, so the same license often arrives as different text.
    private func replacesWithoutAsking(_ text: String, _ new: LicensePayload) -> Bool {
        switch state {
        case .unregistered, .notValid, .otherApp: return true
        case .supporter(let stored), .ended(let stored): return token == text || (stored.lid == new.lid && new.pt >= stored.pt)
        }
    }

    /// The pane has taken what the link left (the field and its note).
    public func dismissPendingLink() { clearPending() }

    private func clearPending() { pendingLink = nil; pendingToken = nil }

    // MARK: Focus

    /// Asks for Settings › License. The app opens Settings; the pane shows on its next look.
    public func requestFocus() { pendingFocus = true; focusRequests += 1 }

    /// Whether Settings › License was asked for since the last call.
    public func consumeFocus() -> Bool {
        defer { pendingFocus = false }
        return pendingFocus
    }
}
