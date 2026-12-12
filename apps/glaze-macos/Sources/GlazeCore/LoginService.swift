import Foundation
import ServiceManagement

/// Where the app's background agent is registered with macOS (roadmap M2).
public enum LoginServiceStatus: Equatable, Sendable {
    case notRegistered
    case enabled
    /// Registered, but the person has to allow it in System Settings › Login Items & Extensions.
    case requiresApproval
    case notFound
}

/// Registers the agent whose plist is inside Glaze.app (`Contents/Library/LaunchAgents`). macOS
/// then lists it under Glaze in Login Items & Extensions instead of as an anonymous executable.
/// A protocol so tests can fake it.
public protocol LoginServiceRegistering: Sendable {
    /// Whether this process runs from a bundle that holds the agent's plist. False for
    /// `swift run`, tests and the snapshot renderer: the caller falls back to `service install`.
    var isAvailable: Bool { get }
    var status: LoginServiceStatus { get }
    func register() async throws
    func unregister() async throws
    /// Opens Login Items & Extensions.
    func openSettings()
}

public struct SMLoginService: LoginServiceRegistering {
    /// Its own label, not `service install`'s `net.glaze.bzclient`: macOS keeps a background-item
    /// record per label, and an old record's state would be applied to this agent and block it.
    public static let plistName = "net.glaze.agent.plist"
    private let bundleURL: URL

    public init(bundleURL: URL = Bundle.main.bundleURL) { self.bundleURL = bundleURL }

    private var service: SMAppService { SMAppService.agent(plistName: Self.plistName) }

    public var isAvailable: Bool {
        bundleURL.pathExtension == "app"
            && FileManager.default.fileExists(
                atPath: bundleURL.appendingPathComponent("Contents/Library/LaunchAgents/\(Self.plistName)").path)
    }

    public var status: LoginServiceStatus {
        switch service.status {
        case .notRegistered: return .notRegistered
        case .enabled: return .enabled
        case .requiresApproval: return .requiresApproval
        case .notFound: return .notFound
        @unknown default: return .notFound
        }
    }

    // The calls block while launchd works (unregister waits for the daemon to stop): not on the main actor.
    public func register() async throws {
        let s = service
        try await Task.detached { try s.register() }.value
    }

    public func unregister() async throws {
        let s = service
        try await Task.detached { try s.unregister() }.value
    }

    public func openSettings() { SMAppService.openSystemSettingsLoginItems() }
}

/// Starts the background daemon: through the app's registered agent when it can, otherwise with
/// `bzclient service install` as before (running from source, tests).
public struct DaemonInstaller: Sendable {
    public enum Outcome: Equatable, Sendable {
        case started
        /// Registered; the person must allow it in System Settings, which is open now.
        case needsApproval
        /// macOS refused the app's agent, so the daemon runs from a LaunchAgents file as before
        /// (listed as an older background item). Says why.
        case startedWithoutRegistration(String)
        case failed(String)
    }

    public let runner: CommandRunning
    public let login: LoginServiceRegistering
    /// The file an older `service install` wrote.
    public let legacyPlist: URL

    public init(runner: CommandRunning, login: LoginServiceRegistering = SMLoginService(),
                legacyPlist: URL = DaemonInstaller.defaultLegacyPlist) {
        self.runner = runner
        self.login = login
        self.legacyPlist = legacyPlist
    }

    public static var defaultLegacyPlist: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/LaunchAgents/net.glaze.bzclient.plist")
    }

    /// (Re)starts the daemon. Registering an agent that is already enabled reloads it, so a
    /// daemon that runs an older binary starts again from the bundle.
    public func start(timeout: TimeInterval? = CommandTimeout.medium) async throws -> Outcome {
        guard login.isAvailable else { return try await install(timeout: timeout) }

        // An older install: take its LaunchAgents file and job away first, so two never run.
        if FileManager.default.fileExists(atPath: legacyPlist.path) {
            let r = try await runner.run(["service", "uninstall"], timeout: timeout)
            guard r.succeeded else { return .failed(r.failureMessage) }
        }
        do {
            if login.status == .enabled { try await login.unregister() }
            try await login.register()
        } catch {
            // `register` also throws when it needs approval or is already registered: the status says.
            switch login.status {
            case .enabled: return .started
            case .requiresApproval: break
            default:
                Log.runner.error("Can't register the background agent: \(error.localizedDescription, privacy: .public)")
                let fallback = try await install(timeout: timeout)
                return fallback == .started ? .startedWithoutRegistration(error.localizedDescription) : fallback
            }
        }
        if login.status == .requiresApproval {
            login.openSettings()
            return .needsApproval
        }
        return .started
    }

    private func install(timeout: TimeInterval?) async throws -> Outcome {
        let r = try await runner.run(["service", "install"], timeout: timeout)
        return r.succeeded ? .started : .failed(r.failureMessage)
    }
}
