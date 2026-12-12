import AppKit
import os
import Sparkle
import GlazeCore

private let log = Logger(subsystem: "net.glaze.app", category: "updates")

/// Sparkle 2 behind `AppUpdaterBackend` (docs/approach/app-updates.md).
///
/// Sparkle checks the feed, verifies the archive's EdDSA signature and the new app's code
/// signature, and installs. Glaze draws the decisions itself: this object is Sparkle's user
/// driver (`SPUUserDriver`), and turns each callback into an `UpdatePhase` that Settings › Updates
/// shows with standard controls, next to the release's notes. Nothing pops up on its own except
/// the one-time permission question; a critical update brings Settings › Updates forward.
@MainActor
public final class SparkleUpdaterBackend: NSObject, AppUpdaterBackend {
    private var updater: SPUUpdater!
    private var observations: [NSKeyValueObservation] = []

    public private(set) var phase: UpdatePhase = .idle { didSet { onChange?() } }
    public var onChange: (() -> Void)?
    public var onFocusRequest: (() -> Void)?

    /// Sparkle's answers, kept until the person decides.
    private var reply: ((SPUUserUpdateChoice) -> Void)?
    private var cancel: (() -> Void)?
    private var expectedBytes: UInt64 = 0
    private var receivedBytes: UInt64 = 0

    override public init() {
        super.init()
        updater = SPUUpdater(hostBundle: .main, applicationBundle: .main, userDriver: self, delegate: nil)
    }

    /// The updater runs only in a bundle that names a feed and an update key (`build-app.sh` adds
    /// both when `GLAZE_FEED_URL` and `GLAZE_SPARKLE_PUBLIC_KEY` are set).
    public static func isConfigured(bundle: Bundle = .main) -> Bool {
        guard bundle.bundleURL.pathExtension == "app" else { return false }
        let feed = bundle.object(forInfoDictionaryKey: "SUFeedURL") as? String
        let key = bundle.object(forInfoDictionaryKey: "SUPublicEDKey") as? String
        return !(feed ?? "").isEmpty && !(key ?? "").isEmpty
    }

    /// The controller the app shows: Sparkle when this build is configured for it, else unavailable.
    public static func makeController(bundle: Bundle = .main, updatedFrom: String? = nil) -> UpdateController {
        let version = AppVersion.short(bundle: bundle) ?? ""
        let changelog = Changelog.bundled(bundle)
        guard isConfigured(bundle: bundle) else {
            return .unavailable(currentVersion: version, changelog: changelog)
        }
        return UpdateController(backend: SparkleUpdaterBackend(), currentVersion: version, changelog: changelog,
                                updatedFrom: updatedFrom)
    }

    public func start() {
        do { try updater.start() } catch {
            log.error("Updater didn't start: \(error.localizedDescription, privacy: .public)")
            phase = .failed(error.localizedDescription)
            return
        }
        log.info("Updater started; feed \(self.updater.feedURL?.absoluteString ?? "none", privacy: .public)")
        let changed: () -> Void = { [weak self] in DispatchQueue.main.async { self?.onChange?() } }
        observations = [
            updater.observe(\.canCheckForUpdates) { _, _ in changed() },
            updater.observe(\.automaticallyChecksForUpdates) { _, _ in changed() },
            updater.observe(\.automaticallyDownloadsUpdates) { _, _ in changed() },
            updater.observe(\.lastUpdateCheckDate) { _, _ in changed() },
        ]
    }

    public func checkForUpdates() { updater.checkForUpdates() }

    public func respond(_ choice: UpdateChoice) {
        switch choice {
        case .install:
            answer(.install)
        case .later:
            answer(.dismiss); phase = .idle
        case .skip:
            answer(.skip); phase = .idle
        case .cancel:
            let c = cancel; cancel = nil; c?()
            phase = .idle
        }
    }

    private func answer(_ choice: SPUUserUpdateChoice) {
        let r = reply; reply = nil; r?(choice)
    }

    public var canCheckForUpdates: Bool { updater.canCheckForUpdates }
    public var automaticallyChecksForUpdates: Bool {
        get { updater.automaticallyChecksForUpdates }
        set { updater.automaticallyChecksForUpdates = newValue }
    }
    public var automaticallyDownloadsUpdates: Bool {
        get { updater.automaticallyDownloadsUpdates }
        set { updater.automaticallyDownloadsUpdates = newValue }
    }
    public var allowsAutomaticUpdates: Bool { updater.allowsAutomaticUpdates }
    public var lastUpdateCheckDate: Date? { updater.lastUpdateCheckDate }

    private static func offer(_ item: SUAppcastItem) -> UpdateOffer {
        // Release notes are embedded as Markdown by scripts/release-update.sh.
        let format = item.itemDescriptionFormat ?? "html"
        let notes = ["markdown", "plain-text"].contains(format) ? item.itemDescription : nil
        return UpdateOffer(version: item.displayVersionString, build: item.versionString, notes: notes,
                           isCritical: item.isCriticalUpdate, date: item.date)
    }

    private func with(_ change: (inout UpdateOffer) -> Void) {
        guard var o = phase.offer else { return }
        change(&o)
        switch phase {
        case .available: phase = .available(o)
        case .downloading(_, let p): phase = .downloading(o, progress: p)
        case .preparing(_, let p): phase = .preparing(o, progress: p)
        case .readyToInstall: phase = .readyToInstall(o)
        case .installing: phase = .installing(o)
        default: break
        }
    }
}

// SPUUserDriver is main-actor isolated: Sparkle calls it on the main thread.
extension SparkleUpdaterBackend: SPUUserDriver {
    /// Once, on the second launch: may Glaze check by itself? A standard alert, with no system
    /// profile sent either way.
    public func show(_ request: SPUUpdatePermissionRequest, reply: @escaping (SUUpdatePermissionResponse) -> Void) {
        let a = NSAlert()
        a.messageText = "Check for Glaze updates automatically?"
        a.informativeText = Strings.updatesPermissionDetail
        a.addButton(withTitle: "Check Automatically")
        a.addButton(withTitle: "Don't Check")
        NSApp.activate(ignoringOtherApps: true)
        let yes = a.runModal() == .alertFirstButtonReturn
        reply(SUUpdatePermissionResponse(automaticUpdateChecks: yes, sendSystemProfile: false))
        onChange?()
    }

    public func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) {
        cancel = cancellation
        phase = .checking
    }

    public func showUpdateFound(with appcastItem: SUAppcastItem, state: SPUUserUpdateState,
                                reply: @escaping (SPUUserUpdateChoice) -> Void) {
        let offer = Self.offer(appcastItem)
        log.info("Update \(offer.version, privacy: .public) found (\(state.userInitiated ? "asked for" : "scheduled", privacy: .public))")
        self.reply = reply
        cancel = nil
        // Downloaded in the background already: installing is one click.
        phase = state.stage == .notDownloaded ? .available(offer) : .readyToInstall(offer)
        if offer.isCritical && !state.userInitiated { onFocusRequest?() }
    }

    public func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {
        let text = String(data: downloadData.data, encoding: .utf8)
        with { $0.notes = text }
    }

    public func showUpdateReleaseNotesFailedToDownloadWithError(_ error: Error) {
        log.error("Release notes didn't download: \(error.localizedDescription, privacy: .public)")
    }

    public func showUpdateNotFoundWithError(_ error: Error, acknowledgement: @escaping () -> Void) {
        phase = .upToDate(checkedAt: Date())
        acknowledgement()
    }

    public func showUpdaterError(_ error: Error, acknowledgement: @escaping () -> Void) {
        log.error("Update failed: \(error.localizedDescription, privacy: .public)")
        phase = .failed(error.localizedDescription)
        reply = nil; cancel = nil
        acknowledgement()
    }

    public func showDownloadInitiated(cancellation: @escaping () -> Void) {
        cancel = cancellation
        expectedBytes = 0; receivedBytes = 0
        if let o = phase.offer { phase = .downloading(o, progress: nil) }
    }

    public func showDownloadDidReceiveExpectedContentLength(_ expectedContentLength: UInt64) {
        expectedBytes = expectedContentLength
    }

    public func showDownloadDidReceiveData(ofLength length: UInt64) {
        receivedBytes += length
        guard let o = phase.offer, expectedBytes > 0 else { return }
        phase = .downloading(o, progress: min(1, Double(receivedBytes) / Double(expectedBytes)))
    }

    public func showDownloadDidStartExtractingUpdate() {
        cancel = nil
        if let o = phase.offer { phase = .preparing(o, progress: nil) }
    }

    public func showExtractionReceivedProgress(_ progress: Double) {
        if let o = phase.offer { phase = .preparing(o, progress: progress) }
    }

    public func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) {
        self.reply = reply
        if let o = phase.offer { phase = .readyToInstall(o) }
    }

    public func showInstallingUpdate(withApplicationTerminated applicationTerminated: Bool,
                                     retryTerminatingApplication: @escaping () -> Void) {
        if let o = phase.offer { phase = .installing(o) }
    }

    public func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) {
        phase = .idle
        acknowledgement()
    }

    public func showUpdateInFocus() { onFocusRequest?() }

    /// The end of every update session. A result the person asked for stays on screen.
    public func dismissUpdateInstallation() {
        reply = nil; cancel = nil
        switch phase {
        case .upToDate, .failed: break
        default: phase = .idle
        }
    }
}
