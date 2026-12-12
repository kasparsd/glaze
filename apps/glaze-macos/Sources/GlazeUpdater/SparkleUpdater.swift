import Foundation
import os
import Sparkle
import GlazeCore

/// Sparkle 2 behind `AppUpdaterBackend` (docs/approach/app-updates.md).
///
/// Sparkle draws the update alert itself: the standard one Mac apps distributed outside the App
/// Store use. Glaze has no Dock icon, so a scheduled check that finds an update uses Sparkle's
/// gentle reminders: the menu shows "Update Available…" instead of a window appearing over
/// whatever the person is doing.
private let log = Logger(subsystem: "net.glaze.app", category: "updates")

@MainActor
public final class SparkleUpdaterBackend: NSObject, AppUpdaterBackend {
    private var controller: SPUStandardUpdaterController!
    private var observations: [NSKeyValueObservation] = []
    public private(set) var availableUpdate: AvailableUpdate? { didSet { onChange?() } }
    public var onChange: (() -> Void)?

    override public init() {
        super.init()
        controller = SPUStandardUpdaterController(startingUpdater: false, updaterDelegate: nil, userDriverDelegate: self)
    }

    private var updater: SPUUpdater { controller.updater }

    /// The updater runs only in a bundle that names a feed and an update key (`build-app.sh` adds
    /// both when `GLAZE_SPARKLE_PUBLIC_KEY` is set).
    public static func isConfigured(bundle: Bundle = .main) -> Bool {
        guard bundle.bundleURL.pathExtension == "app" else { return false }
        let feed = bundle.object(forInfoDictionaryKey: "SUFeedURL") as? String
        let key = bundle.object(forInfoDictionaryKey: "SUPublicEDKey") as? String
        return !(feed ?? "").isEmpty && !(key ?? "").isEmpty
    }

    /// The controller the app shows: Sparkle when this build is configured for it, else unavailable.
    public static func makeController(bundle: Bundle = .main) -> UpdateController {
        isConfigured(bundle: bundle) ? UpdateController(backend: SparkleUpdaterBackend()) : .unavailable()
    }

    public func start() {
        controller.startUpdater()
        log.info("Updater started; feed \(self.updater.feedURL?.absoluteString ?? "none", privacy: .public)")
        let changed: () -> Void = { [weak self] in
            // KVO may fire off the main thread; the interface reads on it.
            DispatchQueue.main.async { self?.onChange?() }
        }
        observations = [
            updater.observe(\.canCheckForUpdates) { _, _ in changed() },
            updater.observe(\.automaticallyChecksForUpdates) { _, _ in changed() },
            updater.observe(\.automaticallyDownloadsUpdates) { _, _ in changed() },
            updater.observe(\.lastUpdateCheckDate) { _, _ in changed() },
        ]
    }

    public func checkForUpdates() { controller.checkForUpdates(nil) }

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
}

// Sparkle calls its user driver delegate on the main thread.
extension SparkleUpdaterBackend: @preconcurrency SPUStandardUserDriverDelegate {
    public var supportsGentleScheduledUpdateReminders: Bool { true }

    /// Show Sparkle's alert straight away only when Glaze is in front (the person is using it);
    /// otherwise keep it for the menu.
    public func standardUserDriverShouldHandleShowingScheduledUpdate(_ update: SUAppcastItem,
                                                                     andInImmediateFocus immediateFocus: Bool) -> Bool {
        immediateFocus
    }

    public func standardUserDriverWillHandleShowingUpdate(_ handleShowingUpdate: Bool, forUpdate update: SUAppcastItem,
                                                          state: SPUUserUpdateState) {
        log.info("Update \(update.displayVersionString, privacy: .public) found; shown by \(handleShowingUpdate ? "Sparkle" : "the menu", privacy: .public)")
        // Sparkle shows nothing for a scheduled update it was told to hold back: the menu does.
        if !handleShowingUpdate { availableUpdate = AvailableUpdate(version: update.displayVersionString) }
    }

    public func standardUserDriverDidReceiveUserAttention(forUpdate update: SUAppcastItem) {
        availableUpdate = nil
    }

    public func standardUserDriverWillFinishUpdateSession() {
        availableUpdate = nil
    }
}
