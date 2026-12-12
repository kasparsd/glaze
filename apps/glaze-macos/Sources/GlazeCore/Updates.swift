import Foundation

/// What a software updater can do. The app plugs Sparkle in (`GlazeUpdater`); snapshots and tests
/// use `FixtureUpdaterBackend`. GlazeCore never links an updater framework.
@MainActor
public protocol AppUpdaterBackend: AnyObject {
    /// Starts the updater. Called once, at launch.
    func start()
    /// Checks now and shows the result, or brings a found update to the front.
    func checkForUpdates()
    var canCheckForUpdates: Bool { get }
    var automaticallyChecksForUpdates: Bool { get set }
    var automaticallyDownloadsUpdates: Bool { get set }
    /// Whether this build may turn on automatic downloads (Sparkle's `SUAllowsAutomaticUpdates`).
    var allowsAutomaticUpdates: Bool { get }
    var lastUpdateCheckDate: Date? { get }
    /// An update a scheduled check found and is waiting to show (gentle reminders); nil once seen.
    var availableUpdate: AvailableUpdate? { get }
    /// Called whenever any of the values above, or a found update, changes.
    var onChange: (() -> Void)? { get set }
}

/// An update a scheduled check found that the person hasn't looked at yet.
public struct AvailableUpdate: Equatable {
    public var version: String
    public init(version: String) { self.version = version }
}

/// The updater as the interface sees it. Holds no update logic: it mirrors the backend.
@MainActor
public final class UpdateController: ObservableObject {
    public enum Availability: Equatable {
        case available
        /// This build has no feed or key (`swift run`, local builds). Nothing checks.
        case unavailable(reason: String)
    }

    public let availability: Availability
    @Published public private(set) var canCheckForUpdates = false
    @Published public private(set) var automaticallyChecksForUpdates = false
    @Published public private(set) var automaticallyDownloadsUpdates = false
    @Published public private(set) var allowsAutomaticUpdates = false
    @Published public private(set) var lastUpdateCheckDate: Date?
    /// Set by a scheduled check that found an update; cleared once the person has seen it.
    @Published public private(set) var availableUpdate: AvailableUpdate?

    private let backend: AppUpdaterBackend?

    public init(backend: AppUpdaterBackend) {
        self.backend = backend
        self.availability = .available
        backend.onChange = { [weak self] in self?.pull() }
        pull()
    }

    private init(unavailable reason: String) {
        self.backend = nil
        self.availability = .unavailable(reason: reason)
    }

    public static func unavailable(_ reason: String = Strings.updatesUnavailableInBuild) -> UpdateController {
        UpdateController(unavailable: reason)
    }

    /// For views shown without an updater (snapshots, previews).
    public static let none = UpdateController.unavailable()

    public var isAvailable: Bool { availability == .available }

    public func start() { backend?.start(); pull() }

    public func checkForUpdates() { backend?.checkForUpdates() }

    public func setAutomaticallyChecks(_ on: Bool) {
        backend?.automaticallyChecksForUpdates = on
        pull()
    }

    public func setAutomaticallyDownloads(_ on: Bool) {
        backend?.automaticallyDownloadsUpdates = on
        pull()
    }

    private func pull() {
        guard let b = backend else { return }
        canCheckForUpdates = b.canCheckForUpdates
        automaticallyChecksForUpdates = b.automaticallyChecksForUpdates
        automaticallyDownloadsUpdates = b.automaticallyDownloadsUpdates
        allowsAutomaticUpdates = b.allowsAutomaticUpdates
        lastUpdateCheckDate = b.lastUpdateCheckDate
        availableUpdate = b.availableUpdate
    }

    /// The menu item's title: a found update is named, otherwise it's a plain check.
    public var menuItemTitle: String {
        availableUpdate == nil ? "Check for Updates…" : "Update Available…"
    }

    public func lastCheckedText(now: Date) -> String {
        guard let d = lastUpdateCheckDate else { return "Never" }
        return Strings.relativeTime(from: d, now: now)
    }
}

/// A backend with fixed values, for snapshots and tests.
@MainActor
public final class FixtureUpdaterBackend: AppUpdaterBackend {
    public var canCheckForUpdates: Bool
    public var automaticallyChecksForUpdates: Bool { didSet { onChange?() } }
    public var automaticallyDownloadsUpdates: Bool { didSet { onChange?() } }
    public var allowsAutomaticUpdates: Bool
    public var lastUpdateCheckDate: Date?
    public var availableUpdate: AvailableUpdate? { didSet { onChange?() } }
    public var onChange: (() -> Void)?
    public private(set) var checks = 0
    public private(set) var started = false

    public init(canCheck: Bool = true, automaticallyChecks: Bool = true, automaticallyDownloads: Bool = false,
                allowsAutomaticUpdates: Bool = true, lastCheck: Date? = nil, availableUpdate: AvailableUpdate? = nil) {
        self.availableUpdate = availableUpdate
        canCheckForUpdates = canCheck
        automaticallyChecksForUpdates = automaticallyChecks
        automaticallyDownloadsUpdates = automaticallyDownloads
        self.allowsAutomaticUpdates = allowsAutomaticUpdates
        lastUpdateCheckDate = lastCheck
    }

    public func start() { started = true }
    /// Like Sparkle: checking shows a found update, so it no longer waits in the menu.
    public func checkForUpdates() { checks += 1; availableUpdate = nil }
}

/// Which build of the app ran last, to spot the first launch after an update.
public struct LaunchHistory {
    public static let key = "lastLaunchedBuild"
    private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) { self.defaults = defaults }

    /// Records `build` as the one running now. Returns the build that ran before it when this is
    /// the first launch of a different build, and `nil` on a first launch ever or a relaunch of
    /// the same build.
    @discardableResult
    public func recordLaunch(build: String) -> String? {
        let previous = defaults.string(forKey: Self.key)
        defaults.set(build, forKey: Self.key)
        guard let previous, previous != build else { return nil }
        return previous
    }

    /// The running app's `CFBundleVersion`, or nil outside a bundle (`swift run`).
    public static func currentBuild(bundle: Bundle = .main) -> String? {
        guard bundle.bundleURL.pathExtension == "app" else { return nil }
        return bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String
    }
}

/// The running app's version as people read it: "0.2.0 (412)".
public enum AppVersion {
    public static func display(bundle: Bundle = .main) -> String {
        guard bundle.bundleURL.pathExtension == "app",
              let short = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
        else { return "Development build" }
        let build = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String
        return build.map { "\(short) (\($0))" } ?? short
    }
}
