import Foundation

// App updates (docs/approach/app-updates.md). GlazeCore holds the state the interface shows and
// never links an updater framework: the app plugs Sparkle in (`GlazeUpdater`); snapshots and tests
// use `FixtureUpdaterBackend`.

/// An update the feed offers: what people decide on.
public struct UpdateOffer: Equatable {
    /// "0.2.0", what people read.
    public var version: String
    /// "412", the `CFBundleVersion` the feed compares.
    public var build: String
    /// That release's notes from the feed, Markdown (its `CHANGELOG.md` section). Nil until they arrive.
    public var notes: String?
    /// The feed marks it critical: a fix people should not put off.
    public var isCritical: Bool
    public var date: Date?

    public init(version: String, build: String, notes: String? = nil, isCritical: Bool = false, date: Date? = nil) {
        self.version = version; self.build = build; self.notes = notes; self.isCritical = isCritical; self.date = date
    }

    /// The notes as a release, for the same view the bundled changelog uses.
    public var release: Changelog.Release? {
        guard let notes else { return nil }
        let parsed = Changelog.parse(notes, version: version)
        return parsed.release(version) ?? parsed.releases.first
    }
}

/// Where an update is. The updater moves it; the interface only shows it and answers.
public enum UpdatePhase: Equatable {
    case idle
    /// A check someone asked for is running.
    case checking
    /// The last check someone asked for found nothing newer.
    case upToDate(checkedAt: Date)
    /// Found and waiting for a decision.
    case available(UpdateOffer)
    /// `progress` is 0…1, or nil while the size is unknown.
    case downloading(UpdateOffer, progress: Double?)
    case preparing(UpdateOffer, progress: Double?)
    /// Downloaded and checked; installs on Install and Relaunch, or when Glaze quits.
    case readyToInstall(UpdateOffer)
    case installing(UpdateOffer)
    case failed(String)

    public var offer: UpdateOffer? {
        switch self {
        case .available(let o), .downloading(let o, _), .preparing(let o, _), .readyToInstall(let o), .installing(let o): return o
        default: return nil
        }
    }

    /// Busy: no new check, and the buttons that start one are disabled.
    public var isBusy: Bool {
        switch self {
        case .checking, .downloading, .preparing, .installing: return true
        default: return false
        }
    }
}

/// What the person chose for an offered update.
public enum UpdateChoice: Equatable {
    /// Download if needed, then install and relaunch.
    case install
    /// Not now; the updater reminds later.
    case later
    /// Don't offer this version again.
    case skip
    /// Stop a download in progress.
    case cancel
}

/// What a software updater can do.
@MainActor
public protocol AppUpdaterBackend: AnyObject {
    /// Starts the updater. Called once, at launch.
    func start()
    /// Checks now; the result arrives as a phase.
    func checkForUpdates()
    func respond(_ choice: UpdateChoice)
    var phase: UpdatePhase { get }
    var canCheckForUpdates: Bool { get }
    var automaticallyChecksForUpdates: Bool { get set }
    var automaticallyDownloadsUpdates: Bool { get set }
    /// Whether this build may turn on automatic installs (Sparkle's `SUAllowsAutomaticUpdates`).
    var allowsAutomaticUpdates: Bool { get }
    var lastUpdateCheckDate: Date? { get }
    /// Called whenever anything above changes.
    var onChange: (() -> Void)? { get set }
    /// Called when the updater wants the person to see the update now (a critical update, or
    /// "show it" from Sparkle). The app opens Settings › Updates.
    var onFocusRequest: (() -> Void)? { get set }
}

/// The updater as the interface sees it. Holds no update logic: it mirrors the backend and adds
/// what the app knows itself (its changelog, and whether this launch followed an update).
@MainActor
public final class UpdateController: ObservableObject {
    public enum Availability: Equatable {
        case available
        /// This build has no feed or key (`swift run`, local builds). Nothing checks.
        case unavailable(reason: String)
    }

    public let availability: Availability
    @Published public private(set) var phase: UpdatePhase = .idle
    @Published public private(set) var canCheckForUpdates = false
    @Published public private(set) var automaticallyChecksForUpdates = false
    @Published public private(set) var automaticallyDownloadsUpdates = false
    @Published public private(set) var allowsAutomaticUpdates = false
    @Published public private(set) var lastUpdateCheckDate: Date?
    /// Bumped when Settings › Updates should come to the front.
    @Published public private(set) var focusRequests = 0
    /// This launch followed an update from this version; cleared once the person has seen what changed.
    @Published public private(set) var updatedFrom: String?

    /// The running version and the app's own changelog.
    public let currentVersion: String
    public let changelog: Changelog?

    private let backend: AppUpdaterBackend?

    public init(backend: AppUpdaterBackend, currentVersion: String, changelog: Changelog?, updatedFrom: String? = nil) {
        self.backend = backend
        self.availability = .available
        self.currentVersion = currentVersion
        self.changelog = changelog
        self.updatedFrom = updatedFrom
        backend.onChange = { [weak self] in self?.pull() }
        backend.onFocusRequest = { [weak self] in self?.requestFocus() }
        pull()
    }

    private init(unavailable reason: String, currentVersion: String, changelog: Changelog?) {
        self.backend = nil
        self.availability = .unavailable(reason: reason)
        self.currentVersion = currentVersion
        self.changelog = changelog
    }

    public static func unavailable(_ reason: String = Strings.updatesUnavailableInBuild, currentVersion: String = "",
                                   changelog: Changelog? = nil) -> UpdateController {
        UpdateController(unavailable: reason, currentVersion: currentVersion, changelog: changelog)
    }

    /// For views shown without an updater (snapshots, previews).
    public static let none = UpdateController.unavailable()

    public var isAvailable: Bool { availability == .available }

    public func start() { backend?.start(); pull() }

    public func checkForUpdates() {
        guard !phase.isBusy else { return }
        backend?.checkForUpdates()
        pull()
    }

    public func respond(_ choice: UpdateChoice) { backend?.respond(choice); pull() }

    public func setAutomaticallyChecks(_ on: Bool) { backend?.automaticallyChecksForUpdates = on; pull() }
    public func setAutomaticallyDownloads(_ on: Bool) { backend?.automaticallyDownloadsUpdates = on; pull() }

    /// Asks for Settings › Updates. The app opens Settings; the pane shows on its next look.
    public func requestFocus() { pendingFocus = true; focusRequests += 1 }

    /// Whether Settings › Updates was asked for since the last call.
    public func consumeFocus() -> Bool {
        defer { pendingFocus = false }
        return pendingFocus
    }
    private var pendingFocus = false

    /// The person has read what changed in this version.
    public func acknowledgeWhatsNew() { updatedFrom = nil }

    private func pull() {
        guard let b = backend else { return }
        phase = b.phase
        canCheckForUpdates = b.canCheckForUpdates
        automaticallyChecksForUpdates = b.automaticallyChecksForUpdates
        automaticallyDownloadsUpdates = b.automaticallyDownloadsUpdates
        allowsAutomaticUpdates = b.allowsAutomaticUpdates
        lastUpdateCheckDate = b.lastUpdateCheckDate
    }

    // MARK: Wording

    /// The menu item: it names a found update, otherwise it's a plain check.
    public var menuItemTitle: String {
        switch phase {
        case .readyToInstall: return "Install Update…"
        case .available, .downloading, .preparing, .installing: return "Update Available…"
        default: return "Check for Updates…"
        }
    }

    /// A status line for the menu while an update waits or right after one, nil otherwise.
    public var menuNote: String? {
        switch phase {
        case .available(let o): return o.isCritical ? "Important update: Glaze \(o.version)" : "Glaze \(o.version) is available"
        case .downloading(let o, _), .preparing(let o, _): return "Downloading Glaze \(o.version)…"
        case .readyToInstall(let o): return "Glaze \(o.version) installs when Glaze quits"
        default: return updatedFrom == nil ? nil : "Glaze was updated to \(currentVersion)"
        }
    }

    public func lastCheckedText(now: Date) -> String {
        guard let d = lastUpdateCheckDate else { return "Never" }
        return Strings.relativeTime(from: d, now: now)
    }

    /// Right after an update: what changed since the version this Mac had before, newest first
    /// (or this version's own notes if the old version isn't listed). Empty otherwise; every
    /// release stays one click away in Release Notes….
    public var whatsNew: [Changelog.Release] {
        guard let changelog, let from = updatedFrom else { return [] }
        let since = changelog.releases(after: from, through: currentVersion)
        return since.isEmpty ? changelog.release(currentVersion).map { [$0] } ?? [] : since
    }
}

/// A backend with fixed values, for snapshots and tests.
@MainActor
public final class FixtureUpdaterBackend: AppUpdaterBackend {
    public var phase: UpdatePhase { didSet { onChange?() } }
    public var canCheckForUpdates: Bool
    public var automaticallyChecksForUpdates: Bool { didSet { onChange?() } }
    public var automaticallyDownloadsUpdates: Bool { didSet { onChange?() } }
    public var allowsAutomaticUpdates: Bool
    public var lastUpdateCheckDate: Date?
    public var onChange: (() -> Void)?
    public var onFocusRequest: (() -> Void)?
    public private(set) var checks = 0
    public private(set) var choices: [UpdateChoice] = []
    public private(set) var started = false

    public init(phase: UpdatePhase = .idle, canCheck: Bool = true, automaticallyChecks: Bool = true,
                automaticallyDownloads: Bool = false, allowsAutomaticUpdates: Bool = true, lastCheck: Date? = nil) {
        self.phase = phase
        canCheckForUpdates = canCheck
        automaticallyChecksForUpdates = automaticallyChecks
        automaticallyDownloadsUpdates = automaticallyDownloads
        self.allowsAutomaticUpdates = allowsAutomaticUpdates
        lastUpdateCheckDate = lastCheck
    }

    public func start() { started = true }
    public func checkForUpdates() { checks += 1; phase = .checking }
    public func respond(_ choice: UpdateChoice) {
        choices.append(choice)
        switch (choice, phase) {
        case (.install, .available(let o)): phase = .downloading(o, progress: nil)
        case (.install, .readyToInstall(let o)): phase = .installing(o)
        case (.later, _), (.skip, _), (.cancel, _): phase = .idle
        default: break
        }
    }
}

/// Which build and version of the app ran last, to spot the first launch after an update.
public struct LaunchHistory {
    public static let buildKey = "lastLaunchedBuild"
    public static let versionKey = "lastLaunchedVersion"
    private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) { self.defaults = defaults }

    /// What ran before, when this launch is the first of a different build.
    public struct Previous: Equatable {
        public var build: String
        /// Nil when the earlier build didn't record it.
        public var version: String?
    }

    /// Records the running build and version. Returns what ran before when this is the first
    /// launch of a different build, and `nil` on a first launch ever or a relaunch of the same build.
    @discardableResult
    public func recordLaunch(build: String, version: String) -> Previous? {
        let previous = defaults.string(forKey: Self.buildKey)
        let previousVersion = defaults.string(forKey: Self.versionKey)
        defaults.set(build, forKey: Self.buildKey)
        defaults.set(version, forKey: Self.versionKey)
        guard let previous, previous != build else { return nil }
        return Previous(build: previous, version: previousVersion)
    }

    /// The running app's `CFBundleVersion`, or nil outside a bundle (`swift run`).
    public static func currentBuild(bundle: Bundle = .main) -> String? {
        guard bundle.bundleURL.pathExtension == "app" else { return nil }
        return bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String
    }
}

/// The running app's version.
public enum AppVersion {
    /// "0.2.0", or nil outside a bundle.
    public static func short(bundle: Bundle = .main) -> String? {
        guard bundle.bundleURL.pathExtension == "app" else { return nil }
        return bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
    }

    /// "0.2.0 (412)", as people read it.
    public static func display(bundle: Bundle = .main) -> String {
        guard let short = short(bundle: bundle) else { return "Development build" }
        let build = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String
        return build.map { "\(short) (\($0))" } ?? short
    }
}
