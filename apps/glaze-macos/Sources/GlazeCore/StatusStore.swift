import Foundation

/// Polls `bzclient status --all --json` and exposes the derived overall state.
/// Holds no backup logic: every action is a bzclient command.
///
/// Polling: every `pollInterval` (5 s) while the menu or the setup window is on screen, every
/// `idlePollInterval` (60 s) otherwise, and once immediately when either appears.
@MainActor
public final class StatusStore: ObservableObject {
    public struct Message: Equatable {
        public var text: String
        public var isError: Bool
    }

    @Published public private(set) var report: StatusReport?
    @Published public private(set) var fetchError: String?
    @Published public private(set) var overall: OverallState
    @Published public private(set) var isWorking = false
    @Published public var message: Message?
    /// A recovery key the user hasn't confirmed saving. Memory only; see `PendingRecoveryKey`.
    @Published public private(set) var pendingRecoveryKey: PendingRecoveryKey?
    /// The backup Settings shows; the menu sets it to open a particular one.
    @Published public var selectedBackup: String?
    /// What the menu asked the setup window to do; the window clears it when it starts.
    @Published public private(set) var setupRequest: SetupRequest?

    public let runner: CommandRunning?
    public let dataDirectory: URL
    /// Poll interval while the menu or setup window is visible.
    public let pollInterval: TimeInterval
    /// Poll interval while neither is visible.
    public let idlePollInterval: TimeInterval
    public var now: () -> Date
    private var pollTask: Task<Void, Never>?
    private var isFixture = false
    private var menuVisible = false
    private var setupVisible = false

    public init(runner: CommandRunning?, dataDirectory: URL = BZClientRunner.defaultDataDirectory(),
                pollInterval: TimeInterval = 5, idlePollInterval: TimeInterval = 60,
                now: @escaping () -> Date = Date.init) {
        self.runner = runner
        self.dataDirectory = dataDirectory
        self.pollInterval = pollInterval
        self.idlePollInterval = idlePollInterval
        self.now = now
        self.overall = .notSetUp
        if runner == nil { setError("Can't find the Glaze engine (bzclient)") }
    }

    /// Fixed state for previews and snapshots; never polls.
    public convenience init(report: StatusReport?, fetchError: String? = nil,
                            pendingRecoveryKey: PendingRecoveryKey? = nil, now: @escaping () -> Date = Date.init) {
        self.init(runner: nil, now: now)
        self.isFixture = true
        self.pendingRecoveryKey = pendingRecoveryKey
        self.report = report
        self.fetchError = fetchError
        self.overall = OverallState.derive(report: report, fetchError: fetchError)
    }

    public static func live() -> StatusStore {
        let runner = BZClientRunner.discover()
        return StatusStore(runner: runner,
                           dataDirectory: runner?.effectiveDataDirectory ?? BZClientRunner.defaultDataDirectory())
    }

    public var isPaused: Bool { overall == .paused }

    /// Registered backups, in the order bzclient lists them.
    public var registeredBackups: [BackupStatus] { report?.backups.filter(\.isRegistered) ?? [] }
    /// Backups that can restore and whose folders and recovery key the app can change.
    public var glazeBackups: [BackupStatus] { registeredBackups.filter { !$0.isBackblaze } }
    public var anyBackblaze: Bool { registeredBackups.contains(where: \.isBackblaze) }
    /// Setup was interrupted and no backup has folders: nothing may start a daemon yet.
    public var incompleteBackup: BackupStatus? {
        registeredBackups.allSatisfy(\.hasNoSources) ? registeredBackups.first : nil
    }
    public var updateNeeded: Bool { report?.isNewerThanSupported == true }
    public var backupBelongingToAnotherMac: BackupStatus? { registeredBackups.first(where: \.isMoved) }
    /// Back Up Now / Pause only make sense when a backup exists and the daemon is up.
    public var canAct: Bool {
        switch overall {
        case .notSetUp, .daemonStopped, .needsSetupFinish, .movedToAnotherMac: return false
        default: return (runner != nil || isFixture) && !isWorking
        }
    }

    /// Take Over Backup… is the one thing a moved backup can do, so it must not wait on `canAct`.
    public var canTakeOver: Bool { backupBelongingToAnotherMac != nil && (runner != nil || isFixture) && !isWorking }

    /// Start Glaze Backups needs only the engine, not a running daemon.
    public var canStartService: Bool { (runner != nil || isFixture) && !isWorking }

    /// How often to poll right now.
    public var currentPollInterval: TimeInterval { (menuVisible || setupVisible) ? pollInterval : idlePollInterval }

    public func start() {
        guard pollTask == nil else { return }
        startLoop(refreshFirst: true)
    }

    public func stop() { pollTask?.cancel(); pollTask = nil }

    /// The menu panel opened or closed. Opening refreshes at once and polls fast while it's up.
    public func setMenuVisible(_ visible: Bool) { visibilityChanged(menu: visible, setup: setupVisible) }
    public func setSetupVisible(_ visible: Bool) { visibilityChanged(menu: menuVisible, setup: visible) }

    private func visibilityChanged(menu: Bool, setup: Bool) {
        let wasVisible = menuVisible || setupVisible
        let menuOpened = menu && !menuVisible
        menuVisible = menu; setupVisible = setup
        let isVisible = menu || setup
        guard pollTask != nil else { return }
        // Refresh right away when the menu opens or the first surface appears; otherwise just re-time.
        if menuOpened || (isVisible && !wasVisible) { startLoop(refreshFirst: true) }
        else if isVisible != wasVisible { startLoop(refreshFirst: false) }
    }

    private func startLoop(refreshFirst: Bool) {
        pollTask?.cancel()
        pollTask = Task { [weak self] in
            var first = refreshFirst
            while !Task.isCancelled {
                if first { await self?.refresh() }
                first = true
                let ns = UInt64((self?.currentPollInterval ?? 60) * 1_000_000_000)
                try? await Task.sleep(nanoseconds: ns)
            }
        }
    }

    public func refresh() async {
        guard let runner else { return }
        do {
            let r = try await runner.run(["status", "--all", "--json"])
            guard r.succeeded else { setError(r.failureMessage); return }
            do {
                report = try StatusReport.decode(Data(r.stdout.utf8))
                fetchError = nil
                overall = OverallState.derive(report: report)
            } catch {
                Log.status.error("Can't decode status JSON: \(String(describing: error), privacy: .public)")
                setError("Unexpected output from bzclient")
            }
        } catch is CancellationError {
            return
        } catch {
            Log.status.error("Can't run bzclient status: \(error.localizedDescription, privacy: .public)")
            setError("Can't run bzclient: \(error.localizedDescription)")
        }
    }

    private func setError(_ text: String) {
        fetchError = text
        overall = OverallState.derive(report: report, fetchError: text)
    }

    // MARK: Actions

    /// `bzclient service install` with the bundled binary: (re)starts the background daemon.
    /// Never for a backup with no folders: that goes through finishing setup (`needsSetupFinish`).
    public func startService() async {
        if incompleteBackup != nil {
            message = Message(text: "Choose the folders to back up first.", isError: false)
            return
        }
        await installDaemon(success: "Backups started")
    }

    /// Restart a running daemon that runs another engine than the bundled `bzclient`: it started
    /// before an update replaced the binary (docs/approach/app-updates.md#daemon-handover).
    /// Engines too old to report a version fall back to `appWasUpdated` (the first launch of a new
    /// build). The app calls this once per launch, from a bundle only: `service install` points the
    /// LaunchAgent at the binary that runs it. Does nothing with no daemon or unfinished setup.
    public func restartDaemonIfOutdated(appWasUpdated: Bool) async {
        if report == nil { await refresh() }
        guard let r = report, let d = r.daemon, !d.isStopped, incompleteBackup == nil else { return }
        let versionsUnknown = d.version == nil || r.engineVersion == nil
        guard r.daemonRunsOtherVersion || (versionsUnknown && appWasUpdated) else { return }
        Log.status.info("Restarting the daemon (\(d.version ?? "unknown", privacy: .public)) on the bundled engine (\(r.engineVersion ?? "unknown", privacy: .public))")
        await installDaemon(success: Strings.daemonRestartedAfterUpdate)
    }

    public func backUpNow() async {
        await perform(["backup", "--all"], timeout: CommandTimeout.none, success: Strings.backUpNowFinished(anyBackblaze: anyBackblaze))
    }

    public func togglePause() async {
        await perform([isPaused ? "resume" : "pause"], timeout: CommandTimeout.medium, success: isPaused ? "Backups resumed" : "Backups paused")
    }

    /// `bzclient --profile <name> restore <path> --to <dest> [--version <uploaded_at>]`. Returns the
    /// outcome (also in `message`) so a caller can show bzclient's own error text.
    @discardableResult
    public func restore(path: String, to destination: String, backup: String, version: Double? = nil) async -> Message? {
        var args = ["--profile", backup, "restore", path, "--to", destination]
        if let version { args += ["--version", String(Int(version))] }
        return await perform(args, timeout: CommandTimeout.none, success: "Restored to \(destination)")
    }

    /// The window's view of restoring: the same commands as `restore`, listing through `ls`.
    public func makeRestoreBrowser() -> RestoreBrowserModel {
        RestoreBrowserModel(
            catalog: runner.map { RunnerRestoreCatalog(runner: $0) },
            restore: { [weak self] backup, path, dest, version in
                await self?.restore(path: path, to: dest, backup: backup, version: version)
            })
    }

    /// `bzclient --profile <name> takeover`: make this Mac the owner of a backup another Mac registered.
    public func takeOver(backup: String) async {
        await perform(["--profile", backup, "takeover"], timeout: CommandTimeout.medium, success: "This Mac now owns \(backup)")
    }

    /// `bzclient --profile <name> sources set <paths…>`: the folders this backup covers, replacing the
    /// list (excludes are kept). A running daemon notices the change itself; nothing is scanned or
    /// uploaded here. Returns the outcome (also in `message`) so Settings can show the engine's error.
    @discardableResult
    public func setSources(_ paths: [String], backup name: String) async -> Message? {
        guard !paths.isEmpty else { return nil } // never leave a backup with no folders
        return await perform(["--profile", name, "sources", "set"] + paths, timeout: CommandTimeout.medium,
                             success: "Folders saved")
    }

    /// Adds the picked folders to a backup and returns what was left out or merged.
    public func addFolders(_ picked: [String], to backup: BackupStatus) async -> [String] {
        guard let runner, !picked.isEmpty else { return [] }
        let skipped = await FolderSelection.skipped(picked, backup: backup.name, runner: runner)
        let added = FolderSelection.add(picked, to: backup.sources, skipped: skipped)
        if added.folders != backup.sources { await setSources(added.folders, backup: backup.name) }
        return added.notes
    }

    /// `bzclient --profile <name> remove`: stop backing it up from this Mac. What was uploaded stays,
    /// and the engine moves the keys aside rather than deleting them. Waits for the batch in flight.
    public func removeBackup(_ name: String) async {
        // This app holds the only copy of a key that was never saved: it has to be saved first.
        guard !hasUnsavedRecoveryKey(for: name) else { return }
        let title = registeredBackups.first { $0.name == name }?.displayName ?? name
        let outcome = await perform(["--profile", name, "remove"], timeout: CommandTimeout.medium,
                                    success: "Removed “\(title)”")
        guard outcome?.isError == false else { return }
        if selectedBackup == name { selectedBackup = nil }
    }

    // MARK: Recovery key and setup requests

    public func hasUnsavedRecoveryKey(for backup: String) -> Bool { pendingRecoveryKey?.backup == backup }

    public func holdRecoveryKey(_ key: PendingRecoveryKey) { pendingRecoveryKey = key }

    /// The user confirmed they saved it: forget it.
    public func confirmRecoveryKey() { pendingRecoveryKey = nil }

    public func requestSetup(_ request: SetupRequest) { setupRequest = request }
    public func clearSetupRequest() { setupRequest = nil }

    /// Where the background agent is registered (tests replace it).
    public var loginService: LoginServiceRegistering = SMLoginService()
    /// The LaunchAgents file an older install wrote (tests replace it).
    public var legacyServicePlist = DaemonInstaller.defaultLegacyPlist

    /// Starts the daemon through the app's registered agent, or `service install` outside a bundle.
    private func installDaemon(success: String) async {
        guard let runner else { return }
        isWorking = true
        message = nil
        defer { isWorking = false }
        do {
            let installer = DaemonInstaller(runner: runner, login: loginService, legacyPlist: legacyServicePlist)
            switch try await installer.start() {
            case .started: message = Message(text: success, isError: false)
            case .needsApproval: message = Message(text: Strings.loginItemNeedsApproval, isError: false)
            case .startedWithoutRegistration(let why): message = Message(text: Strings.loginItemNotRegistered(why), isError: true)
            case .failed(let text): message = Message(text: text, isError: true)
            }
        } catch is CancellationError {
            return
        } catch {
            Log.runner.error("Can't start the daemon: \(error.localizedDescription, privacy: .public)")
            message = Message(text: "Can't run bzclient: \(error.localizedDescription)", isError: true)
        }
        await refresh()
    }

    @discardableResult
    private func perform(_ args: [String], timeout: TimeInterval?, success: String) async -> Message? {
        guard let runner else { return nil }
        isWorking = true
        message = nil
        defer { isWorking = false }
        do {
            let r = try await runner.run(args, timeout: timeout)
            message = r.succeeded ? Message(text: success, isError: false)
                                  : Message(text: r.failureMessage, isError: true)
        } catch is CancellationError {
            return nil
        } catch {
            Log.runner.error("Can't run bzclient: \(error.localizedDescription, privacy: .public)")
            message = Message(text: "Can't run bzclient: \(error.localizedDescription)", isError: true)
        }
        let outcome = message
        await refresh()
        return outcome
    }
}
