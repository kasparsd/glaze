import Foundation

/// The setup flow: what the person came to do → sign in (destination, email, password and any code on one page) → recovery key →
/// folders → finishing → done. The recovery key comes first on purpose: it exists the moment the
/// backup is registered, so it is shown then, and nothing else can lose it. The same sheet also
/// resumes an interrupted setup, changes folders later, and shows a new recovery key (`Purpose`).
/// Holds no backup logic: sign-in, the folder scan and the service install are all bzclient commands.
@MainActor
public final class SetupCoordinator: ObservableObject {
    public enum Step: Equatable {
        /// First run: "What would you like to do?"
        case welcome
        /// Carrying on the Backblaze app's backup: a read-only check, then the takeover.
        case takeover
        case signIn
        /// The server asked for a second factor: `totp`, `sms`, `email`, …
        case code(String)
        case recoveryKey
        case folders
        case finishing
        case done
        /// "Create a new recovery key?": the warning before `recovery setup` runs.
        case newKeyIntro
        /// Allow Full Disk Access: before taking over, before starting folders that include protected
        /// places, or from the menu when access was lost.
        case fullDiskAccess
    }

    /// What this run of the sheet is for.
    public enum Purpose: Equatable {
        /// Sign in and set up from the start.
        case setup
        /// A backup is registered but has no folders (setup was interrupted).
        case finishSetup(backup: String)
        /// Show a recovery key: a new one (`recovery setup`) or one never confirmed.
        case recoveryKey(backup: String)
        /// Sign in to one more backup beside the existing ones.
        case addBackup
        /// Only the Full Disk Access page, from the menu.
        case fullDiskAccess
    }

    /// Where the Full Disk Access page goes next, whether or not access was given.
    public enum AfterAccess: Equatable {
        /// Back to the takeover page, and run its check.
        case takeoverCheck
        /// Record the folders and start (the folders page's button).
        case finishing
        /// Close the window.
        case close
    }

    public enum DestinationChoice: Equatable { case glazeServer, backblaze }

    /// The answer on the welcome screen.
    public enum Intent: Equatable, CaseIterable {
        /// Carry on the backup of the Backblaze app installed on this computer.
        case takeover
        case backup
        case restore
        case replace

        /// Restore and replace aren't built yet. The screen shows the full design; continuing
        /// with them says so.
        public var isAvailable: Bool { self == .backup || self == .takeover }
    }

    @Published public private(set) var step: Step = .welcome
    @Published public private(set) var purpose: Purpose = .setup
    @Published public var intent: Intent = .backup
    /// Continue was chosen for a flow that isn't built yet.
    @Published public var isShowingNotBuilt = false
    /// The official Backblaze app is installed, so taking over from it is offered.
    public let hasBackblazeApp: Bool
    /// What the read-only check of the Backblaze app's backup found.
    @Published public private(set) var takeoverFindings: Takeover.Findings?
    @Published public private(set) var takeoverProblem: Takeover.Problem?
    /// The takeover itself is running: it writes, so it can't be cancelled.
    @Published public private(set) var isTakingOver = false
    /// This backup was taken over from the Backblaze app.
    @Published public private(set) var tookOver = false
    public private(set) var takeoverTask: Task<Void, Never>?
    @Published public var choice: DestinationChoice = .backblaze
    @Published public var serverURL = ""
    @Published public var email = ""
    /// Kept in memory only until the backup is registered, so a new text message can be asked for.
    @Published public var password = ""
    /// A new text message was just asked for.
    @Published public private(set) var codeResent = false
    @Published public var backupName: String
    /// What the user calls a backup being added.
    @Published public var displayName = ""
    /// The backups already there, while adding one.
    @Published public private(set) var existingBackups: [BackupStatus] = []
    private let defaultName: String
    /// The two-factor code.
    @Published public var answer = ""
    @Published public private(set) var folders: [String]
    @Published public private(set) var folderNotes: [String] = []
    @Published public private(set) var recoveryKey: String?
    /// The engine's note about the key on screen (`recovery setup --json` `warning`).
    @Published public private(set) var recoveryWarning: String?
    @Published public var recoveryConfirmed = false
    /// Shown on the current step; the user stays on that step.
    @Published public private(set) var errorMessage: String?
    @Published public private(set) var isBusy = false
    @Published public private(set) var registration: SigninRegistration?
    /// What the finishing step is doing, for display.
    @Published public private(set) var finishStatus = ""
    /// The engine's last `access --json` answer, while the Full Disk Access page is up.
    @Published public private(set) var access: FullDiskAccess.Report?
    /// System Settings was opened from the page.
    @Published public private(set) var openedPrivacySettings = false
    /// The daemon was restarted so it reads with the new access.
    @Published public private(set) var restartedService = false
    /// How this Mac's System Settings grants access.
    public let accessFlow: FullDiskAccess.Flow
    public private(set) var afterAccess: AfterAccess = .close
    public private(set) var accessTask: Task<Void, Never>?
    /// How often the page asks the engine again.
    var accessPollInterval: UInt64 = 1_500_000_000

    public let runner: BZClientRunner?
    public private(set) var finishTask: Task<Void, Never>?
    public private(set) var keyTask: Task<Void, Never>?
    public var onFinished: () -> Void = {}
    /// The key must outlive this window: the app keeps it (in memory) until it's confirmed.
    public var onRecoveryKeyHeld: (PendingRecoveryKey) -> Void = { _ in }
    public var onRecoveryKeyConfirmed: () -> Void = {}
    /// Whether finishing starts the background service. Changing folders of a running backup doesn't.
    public private(set) var installsService = true
    /// Where the background agent is registered (tests replace it).
    public var loginService: LoginServiceRegistering = SMLoginService()
    /// The LaunchAgents file an older install wrote (tests replace it).
    public var legacyServicePlist = DaemonInstaller.defaultLegacyPlist
    /// Shown on the final screen.
    @Published public private(set) var recoveryKeySaved = false
    @Published public private(set) var savedFolders: [String] = []
    private var session: SigninSession?
    private var sessionTask: Task<Void, Never>?
    /// What the running sign-in was started with; a change means starting again.
    private var sessionArguments: [String] = []
    /// The password still to send when the engine asks for it.
    private var passwordToSend: String?
    /// The engine asked for the password again (the last one was wrong).
    private var awaitingPassword = false

    public init(runner: BZClientRunner?, backupName: String = SetupCoordinator.defaultBackupName(),
                homeFolder: String = NSHomeDirectory(),
                hasBackblazeApp: Bool = FileManager.default.fileExists(atPath: "/Library/Backblaze.bzpkg"),
                accessFlow: FullDiskAccess.Flow = .current) {
        self.runner = runner
        self.accessFlow = accessFlow
        self.hasBackblazeApp = hasBackblazeApp
        self.intent = hasBackblazeApp ? .takeover : .backup
        self.backupName = backupName
        self.defaultName = backupName
        self.folders = [homeFolder]
    }

    public static func live(store: StatusStore) -> SetupCoordinator {
        let c = SetupCoordinator(runner: BZClientRunner.discover())
        c.onFinished = { Task { await store.refresh() } }
        c.onRecoveryKeyHeld = { store.holdRecoveryKey($0) }
        c.onRecoveryKeyConfirmed = { store.confirmRecoveryKey() }
        return c
    }

    // MARK: Naming and validation

    /// Keeps `[A-Za-z0-9._-]`; anything else (runs of it) becomes a single `-`.
    nonisolated public static func sanitizeBackupName(_ raw: String, fallback: String = "my-mac") -> String {
        var out = ""
        var lastDash = false
        for ch in raw.unicodeScalars {
            let ok = (ch.value < 128) && (CharacterSet.alphanumerics.contains(ch) || ch == "." || ch == "_" || ch == "-")
            if ok { out.unicodeScalars.append(ch); lastDash = (ch == "-") }
            else if !lastDash { out += "-"; lastDash = true }
        }
        let trimmed = out.trimmingCharacters(in: CharacterSet(charactersIn: "-."))
        return trimmed.isEmpty ? fallback : trimmed
    }

    /// The Mac's computer name, sanitized.
    nonisolated public static func defaultBackupName(computerName: String? = Host.current().localizedName) -> String {
        sanitizeBackupName(computerName ?? "")
    }

    /// An id for a new backup made from its display name, not used by any in `taken`.
    nonisolated public static func newBackupID(_ displayName: String, taken: [String]) -> String {
        // An id that starts with "-" would be read as an option by `--profile`.
        let trimmed = String(sanitizeBackupName(displayName, fallback: "backup").drop { $0 == "-" })
        let base = trimmed.isEmpty ? "backup" : trimmed
        let used = Set(taken.map { $0.lowercased() })
        var id = base
        var n = 1
        while used.contains(id.lowercased()) { n += 1; id = "\(base)-\(n)" }
        return id
    }

    private var trimmedDisplayName: String { displayName.trimmingCharacters(in: .whitespacesAndNewlines) }
    /// What a new backup is called if the name is left empty: where it goes.
    public var defaultDisplayName: String {
        let base = choice == .backblaze ? "Backblaze" : Self.validateServerURL(serverURL)?.host ?? "My server"
        let used = Set(existingBackups.map { $0.displayName.lowercased() })
        var name = base
        var n = 1
        while used.contains(name.lowercased()) { n += 1; name = "\(base) \(n)" }
        return name
    }

    /// The new backup's name: what was typed, else where it goes.
    public var effectiveName: String { trimmedDisplayName.isEmpty ? defaultDisplayName : trimmedDisplayName }

    /// Another backup already goes by this name.
    public var isNameTaken: Bool {
        purpose == .addBackup
            && existingBackups.contains { $0.displayName.caseInsensitiveCompare(trimmedDisplayName) == .orderedSame }
    }

    /// An http(s) URL with a host, or nil.
    nonisolated public static func validateServerURL(_ text: String) -> URL? {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.contains(" "), let u = URL(string: t), let scheme = u.scheme?.lowercased(),
              scheme == "http" || scheme == "https", let host = u.host, !host.isEmpty else { return nil }
        return u
    }

    nonisolated public static func looksLikeEmail(_ text: String) -> Bool {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = t.split(separator: "@", omittingEmptySubsequences: false)
        return parts.count == 2 && !parts[0].isEmpty && parts[1].contains(".") && !t.contains(" ")
    }

    /// The `--server` argument: the URL, or `production` for Backblaze.
    public var serverArgument: String? {
        switch choice {
        case .backblaze: return "production"
        case .glazeServer: return Self.validateServerURL(serverURL)?.absoluteString
        }
    }

    public var isBackblaze: Bool { (registration?.destination ?? (choice == .backblaze ? "backblaze" : "glaze")) == "backblaze" }
    public var canSignIn: Bool {
        serverArgument != nil && Self.looksLikeEmail(email) && !password.isEmpty && !isNameTaken && !isBusy
    }
    public var canSubmitAnswer: Bool { !answer.isEmpty && !isBusy }
    public var canContinueRecovery: Bool { recoveryConfirmed }
    /// A key is on screen or waiting that the user hasn't confirmed saving.
    public var hasUnsavedRecoveryKey: Bool { recoveryKey != nil && !recoveryConfirmed }
    public var backupInUse: String? {
        switch purpose {
        case .setup, .addBackup: return registration?.backup ?? backupName
        case .finishSetup(let b), .recoveryKey(let b): return b
        case .fullDiskAccess: return nil
        }
    }
    public var serverDisplayName: String? {
        guard let server = registration?.server, !server.isEmpty else { return nil }
        if server == "production" || isBackblaze { return "Backblaze" }
        return URL(string: server)?.host ?? server
    }

    // MARK: Welcome

    /// What the welcome screen offers, in order. A new backup is always there.
    public var intents: [Intent] { Intent.allCases.filter { $0 != .takeover || hasBackblazeApp } }
    public func continueFromWelcome() {
        guard step == .welcome else { return }
        guard intent.isAvailable else { isShowingNotBuilt = true; return }
        step = intent == .takeover ? .takeover : .signIn
    }

    // MARK: Taking over

    /// `inherit --dry-run`: reads the Backblaze app's backup and changes nothing. Glaze needs the
    /// same access as the Backblaze app first, so without it the Full Disk Access page comes first.
    public func checkTakeover() { checkTakeover(askingForAccess: true) }

    private func checkTakeover(askingForAccess: Bool) {
        guard step == .takeover, !isBusy else { return }
        guard let runner else { takeoverProblem = Takeover.Problem("Can't find the Glaze engine (bzclient)"); return }
        takeoverProblem = nil
        isBusy = true
        let arguments = Takeover.checkArguments(backup: backupName)
        takeoverTask = Task { [weak self] in
            if askingForAccess, let report = await self?.probeAccess(), !report.refused.isEmpty {
                guard let self, !Task.isCancelled else { return }
                self.isBusy = false
                self.showAccess(report, then: .takeoverCheck)
                return
            }
            let outcome: Result<CommandResult, Error>
            do { outcome = .success(try await runner.run(arguments, timeout: CommandTimeout.none)) }
            catch { outcome = .failure(error) }
            // Cancelled: the person left the page.
            guard let self, !Task.isCancelled else { return }
            self.isBusy = false
            switch outcome {
            case .success(let r) where r.succeeded:
                guard let found = Takeover.Findings.parse(r.stdout) else {
                    self.takeoverProblem = Takeover.Problem(Strings.takeoverFailed)
                    return
                }
                if found.inLog == 0 { self.takeoverProblem = Takeover.Problem(Strings.takeoverNothingThere) }
                else { self.takeoverFindings = found }
            case .success(let r): self.takeoverProblem = .from(r.failureMessage)
            case .failure(let e): self.takeoverProblem = Takeover.Problem("Can't run bzclient: \(e.localizedDescription)")
            }
        }
    }

    /// `inherit`: creates the Glaze backup that carries on the Backblaze app's. The engine refuses,
    /// writing nothing, while that app is running.
    public func takeOver() {
        guard step == .takeover, takeoverFindings != nil, !isBusy else { return }
        guard let runner else { takeoverProblem = Takeover.Problem("Can't find the Glaze engine (bzclient)"); return }
        takeoverProblem = nil
        isBusy = true
        isTakingOver = true
        let name = backupName
        // Not cancelled by closing the window, and the app is told even if the window is gone.
        takeoverTask = Task { [self, finished = onFinished] in
            let outcome: Result<CommandResult, Error>
            do { outcome = .success(try await runner.run(Takeover.applyArguments(backup: name), timeout: CommandTimeout.none)) }
            catch { outcome = .failure(error) }
            isBusy = false
            isTakingOver = false
            switch outcome {
            case .success(let r) where r.succeeded:
                tookOver = true
                registration = SigninRegistration(backup: name, server: "production", destination: "backblaze")
                step = .folders
                finished()
            case .success(let r): takeoverProblem = .from(r.failureMessage)
            case .failure(let e): takeoverProblem = Takeover.Problem("Can't run bzclient: \(e.localizedDescription)")
            }
        }
    }

    private func clearTakeover() {
        if !isTakingOver { takeoverTask?.cancel(); takeoverTask = nil }
        takeoverFindings = nil; takeoverProblem = nil
    }

    // MARK: Signing in

    /// Starts `bzclient signin`, or sends a corrected password to the one already waiting for it.
    public func signIn() {
        guard step == .signIn, canSignIn, let server = serverArgument else { return }
        if purpose == .addBackup {
            backupName = Self.newBackupID(effectiveName, taken: existingBackups.map(\.name))
        }
        if awaitingPassword, let session, sessionArguments == arguments(server: server) {
            errorMessage = nil
            isBusy = true
            awaitingPassword = false
            session.answer(password)
        } else {
            startSession(server: server)
        }
    }

    private var trimmedEmail: String { email.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var label: String? { purpose == .addBackup ? effectiveName : nil }
    private func arguments(server: String) -> [String] {
        SigninSession.arguments(backup: backupName, server: server, email: trimmedEmail, label: label)
    }

    private func startSession(server: String) {
        guard let runner else { errorMessage = "Can't find the Glaze engine (bzclient)"; return }
        abortSession()
        errorMessage = nil
        codeResent = false
        isBusy = true
        let s = SigninSession(binary: runner.binary, dataDirectory: runner.dataDirectory,
                              environment: runner.baseEnvironment,
                              backup: backupName, server: server, email: trimmedEmail, label: label)
        do { try s.start() } catch {
            isBusy = false
            errorMessage = "Can't run bzclient: \(error.localizedDescription)"
            return
        }
        session = s
        sessionArguments = arguments(server: server)
        passwordToSend = password
        // The callbacks are captured so that a key still arrives after the sheet is gone.
        let name = backupName
        sessionTask = Task { [weak self, hold = onRecoveryKeyHeld, finished = onFinished] in
            for await ev in s.events {
                if let self, self.session === s {
                    self.handle(ev, from: s)
                } else if case .registered(let reg) = ev {
                    // Cancelled too late: the backup exists, so its key must not be lost.
                    if reg.recovery == "ready", let key = reg.recoveryKey {
                        hold(PendingRecoveryKey(key: key, backup: reg.backup ?? name, origin: .setup))
                    }
                    finished()
                }
            }
        }
    }

    /// From the code, back to editing the details (the sign-in in progress is dropped).
    /// From a first run's sign-in or takeover page, back to the welcome screen.
    public func back() {
        if step == .fullDiskAccess, afterAccess != .close {
            accessTask?.cancel(); accessTask = nil
            step = afterAccess == .takeoverCheck ? .takeover : .folders
            return
        }
        if step == .takeover {
            guard !isTakingOver else { return }
            clearTakeover()
            isBusy = false
            step = .welcome
            return
        }
        let previous: Step
        switch step {
        case .code: previous = .signIn
        case .signIn where purpose == .setup && !isBusy: previous = .welcome
        default: return
        }
        abortSession()
        errorMessage = nil
        codeResent = false
        step = previous
    }

    /// Signing in again makes Backblaze text a new code.
    public func resendCode() {
        guard case .code = step, !isBusy, let server = serverArgument else { return }
        answer = ""
        startSession(server: server)
        codeResent = true
    }

    public func submitAnswer() {
        guard canSubmitAnswer, case .code = step, let session else { return }
        errorMessage = nil
        isBusy = true
        session.answer(answer)
        answer = ""
    }

    func handle(_ event: SigninEvent, from s: SigninSession) {
        guard s === session else { return }
        switch event {
        case .challenge(let type) where type == "password":
            if let p = passwordToSend {
                passwordToSend = nil
                s.answer(p)
            } else {
                isBusy = false
                awaitingPassword = true
                step = .signIn
            }
        case .challenge(let type):
            isBusy = false
            step = .code(type)
        case .error(let message, let retryable):
            isBusy = false
            errorMessage = Strings.friendlySigninError(message)
            // The engine texts a new code before asking again.
            if retryable, step == .code("sms"), errorMessage == Strings.badCode { errorMessage = Strings.badTextedCode }
            if !retryable {
                // Fatal: the process is gone. Back to the details to try again.
                session = nil
                awaitingPassword = false
                answer = ""
                step = .signIn
            } else if step == .signIn {
                password = ""
            }
        case .registered(let reg):
            session = nil
            isBusy = false
            registration = reg
            recoveryKey = (reg.recovery == "ready") ? reg.recoveryKey : nil
            recoveryConfirmed = false
            answer = ""
            password = ""
            errorMessage = nil
            // The key exists now. Show it now, before anything else can lose it.
            if let key = recoveryKey {
                onRecoveryKeyHeld(PendingRecoveryKey(key: key, backup: reg.backup ?? backupName, origin: .setup))
                step = .recoveryKey
            } else {
                step = .folders
            }
        }
    }

    private func abortSession() {
        // Busy with nothing left to send means the engine is working on an answer, and may be
        // registering: don't kill it.
        if isBusy, passwordToSend == nil {
            session?.abandon()
        } else {
            session?.cancel()
            sessionTask?.cancel()
        }
        session = nil
        passwordToSend = nil
        awaitingPassword = false
        isBusy = false
        answer = ""
    }

    // MARK: Folders

    public func addFolders(_ paths: [String]) {
        for p in paths where !folders.contains(p) { folders.append(p) }
    }

    /// Folders from the open panel: covered and always-skipped ones are explained in `folderNotes`.
    public func addPicked(_ picked: [String]) async {
        folderNotes = []
        guard !picked.isEmpty else { return }
        var skipped: Set<String> = []
        if let runner {
            skipped = await FolderSelection.skipped(picked, backup: registration?.backup ?? backupName, runner: runner)
        }
        let added = FolderSelection.add(picked, to: folders, skipped: skipped)
        folders = added.folders
        folderNotes = added.notes
    }

    public func removeFolder(_ path: String) { folders.removeAll { $0 == path }; folderNotes = [] }

    public func addFolders(from backup: BackupStatus) { addFolders(backup.sources) }

    /// Starts, unless the folders include places macOS won't let the engine read: then the Full
    /// Disk Access page comes first. An engine that can't say (older, or no answer) never blocks.
    public func continueFromFolders() {
        guard !folders.isEmpty else { errorMessage = "Choose at least one folder to back up."; return }
        guard !isBusy else { return }
        errorMessage = nil
        guard runner != nil else { beginFinishing(); return }
        isBusy = true
        let chosen = folders
        accessTask = Task { [weak self] in
            let report = await self?.probeAccess()
            guard let self, !Task.isCancelled, self.step == .folders else { return }
            self.isBusy = false
            if let report, !report.refused(within: chosen).isEmpty {
                self.showAccess(report, then: .finishing)
            } else {
                self.beginFinishing()
            }
        }
    }

    // MARK: Full Disk Access

    /// `bzclient access --json`, or nil if the engine can't say.
    func probeAccess() async -> FullDiskAccess.Report? {
        guard let runner else { return nil }
        guard let r = try? await runner.run(FullDiskAccess.arguments, timeout: 30), r.succeeded else { return nil }
        return FullDiskAccess.Report.parse(r.stdout)
    }

    private func showAccess(_ report: FullDiskAccess.Report?, then next: AfterAccess) {
        access = report
        afterAccess = next
        openedPrivacySettings = false
        restartedService = false
        step = .fullDiskAccess
        watchAccess()
    }

    /// The page asks the engine again every moment it is up, so the person never has to say
    /// they're done. When access arrives the daemon is restarted: a running process may keep the
    /// answer it started with.
    private func watchAccess() {
        accessTask?.cancel()
        accessTask = Task { [weak self] in
            while let self, !Task.isCancelled, self.step == .fullDiskAccess {
                let wasGranted = self.access?.isGranted == true
                if let report = await self.probeAccess(), !Task.isCancelled, self.step == .fullDiskAccess {
                    self.access = report
                    if report.isGranted, !wasGranted { await self.restartService() }
                }
                let interval = self.accessPollInterval
                try? await Task.sleep(nanoseconds: interval)
            }
        }
    }

    private func restartService() async {
        guard let runner else { return }
        if let r = try? await runner.run(FullDiskAccess.restartArguments, timeout: 30), r.succeeded {
            restartedService = r.stdout.contains("restarted")
        }
    }

    /// The page's places: refused ones, plus (partly granted) the ones that already open. Places
    /// outside the chosen folders don't matter here.
    public var accessPlaces: [FullDiskAccess.Place] {
        guard let access else { return [] }
        let relevant = afterAccess == .finishing ? access.refused(within: folders) + access.readable : access.places
        return access.places.filter { p in relevant.contains(p) && p.readable != nil }
    }

    public var accessGranted: Bool { access?.isGranted == true }
    public var accessPartial: Bool { access?.isPartial == true && !accessGranted }

    /// Open System Settings was clicked (the view opens the link).
    public func didOpenPrivacySettings() { openedPrivacySettings = true }

    /// Continue (granted) or Not Now: either way the flow goes on; the menu keeps the state.
    public func continueFromAccess() {
        guard step == .fullDiskAccess else { return }
        accessTask?.cancel(); accessTask = nil
        switch afterAccess {
        case .takeoverCheck:
            step = .takeover
            checkTakeover(askingForAccess: false)
        case .finishing:
            beginFinishing()
        case .close:
            step = .done
        }
    }

    /// Opens the page from the takeover's "can't read" problem.
    public func allowFullDiskAccess() {
        guard step == .takeover, !isBusy else { return }
        takeoverProblem = nil
        showAccess(nil, then: .takeoverCheck)
    }

    /// False (and no step change) until the user confirmed they saved the key.
    @discardableResult
    public func continueFromRecoveryKey() -> Bool {
        guard recoveryConfirmed, recoveryKey != nil else { return false }
        recoveryKey = nil; recoveryWarning = nil // shown once; don't keep it around
        recoveryKeySaved = true
        onRecoveryKeyConfirmed()
        switch purpose {
        case .recoveryKey:
            savedFolders = []
            step = .done
        default:
            step = .folders
        }
        return true
    }

    /// "Show it again" from the close prompt: back to the key, if there's one waiting.
    public func showRecoveryKey() {
        if recoveryKey != nil { step = .recoveryKey }
    }

    // MARK: New recovery key

    /// `bzclient --profile N recovery setup`: the old key stops working, a new one is printed once.
    public func createNewRecoveryKey() {
        guard case .recoveryKey(let name) = purpose, step == .newKeyIntro, !isBusy else { return }
        guard let runner else { errorMessage = "Can't find the Glaze engine (bzclient)"; return }
        errorMessage = nil
        isBusy = true
        // Not cancelled by closing the window: once it runs, the new key is the only valid one.
        keyTask = Task { [self] in
            let outcome: Result<NewRecoveryKey, SetupError>
            do {
                let r = try await runner.run(["--profile", name, "recovery", "setup", "--json"], timeout: CommandTimeout.medium)
                if !r.succeeded { outcome = .failure(SetupError(r.failureMessage)) }
                else if let key = RecoveryKeyParser.parse(r.stdout) { outcome = .success(key) }
                else { outcome = .failure(SetupError("Glaze couldn't read the new recovery key from the engine's output. Run “bzclient --profile \(name) recovery setup” in Terminal to see it.")) }
            } catch {
                outcome = .failure(SetupError("Can't run bzclient: \(error.localizedDescription)"))
            }
            isBusy = false
            switch outcome {
            case .success(let new):
                onRecoveryKeyHeld(PendingRecoveryKey(key: new.key, backup: name, origin: .rotation, warning: new.warning))
                if purpose == .recoveryKey(backup: name) {
                    recoveryKey = new.key; recoveryWarning = new.warning; recoveryConfirmed = false; step = .recoveryKey
                }
            case .failure(let e):
                errorMessage = e.message
            }
        }
    }

    private struct SetupError: Error { let message: String; init(_ m: String) { message = m } }

    // MARK: Resuming

    /// Point a fresh sheet at what needs doing. Returns whether there is anything to show.
    /// A key that was never confirmed always comes first; then the menu's request; then, with no
    /// request, a registered backup that has no folders. Ignored in the middle of a sign-in.
    @discardableResult
    public func resume(report: StatusReport?, request: SetupRequest?, pending: PendingRecoveryKey?) -> Bool {
        guard ((step == .welcome || step == .signIn) && session == nil) || step == .done else { return true }
        let registered = report?.backups.filter(\.isRegistered) ?? []
        func status(_ name: String) -> BackupStatus? { registered.first { $0.name == name } }
        // An unconfirmed key comes before adding another: the app holds only one.
        // With no backup yet there is nothing to add to: the plain first-run setup is what's wanted.
        if pending == nil, !registered.isEmpty, case .addBackup(let source)? = request {
            reset()
            step = .signIn
            let from = source.flatMap(status)
            purpose = .addBackup
            existingBackups = registered
            displayName = from.map { "\($0.displayName) copy" } ?? ""
            folders = from?.sources ?? []
            email = from?.account ?? ""
            installsService = report?.daemon?.running != true
            return true
        }
        func adopt(_ b: BackupStatus?, name: String) {
            existingBackups = []; displayName = ""
            registration = SigninRegistration(backup: name, server: b?.server, destination: b?.destination ?? "glaze",
                                              recovery: b?.recovery)
            let known = b?.sources ?? []
            folders = known.isEmpty ? [NSHomeDirectory()] : known
            savedFolders = []; recoveryKeySaved = false; errorMessage = nil
            // Folders of a backup whose daemon is already running are picked up by it; no service restart.
            installsService = !(report?.daemon?.running == true) || (b?.hasNoSources ?? true)
        }

        if let pending {
            let b = status(pending.backup)
            adopt(b, name: pending.backup)
            purpose = (pending.origin == .setup && (b?.hasNoSources ?? true)) ? .finishSetup(backup: pending.backup)
                                                                              : .recoveryKey(backup: pending.backup)
            recoveryKey = pending.key; recoveryWarning = pending.warning; recoveryConfirmed = false
            step = .recoveryKey
            return true
        }
        switch request {
        case .finishSetup(let name)?:
            adopt(status(name), name: name); purpose = .finishSetup(backup: name); step = .folders
        case .newRecoveryKey(let name)?:
            adopt(status(name), name: name); purpose = .recoveryKey(backup: name); step = .newKeyIntro
        case .fullDiskAccess?:
            purpose = .fullDiskAccess
            showAccess(nil, then: .close)
        case .showRecoveryKey?, .addBackup?:
            return false // nothing pending (already confirmed); adding was handled above
        case .start?, nil:
            guard let b = registered.first(where: \.hasNoSources) else { return false }
            adopt(b, name: b.name); purpose = .finishSetup(backup: b.name); step = .folders
        }
        return true
    }

    // MARK: Finishing

    private func beginFinishing() {
        step = .finishing
        finishTask = Task { [weak self] in await self?.runFinish() }
    }

    public func retryFinish() {
        guard step == .finishing, finishTask == nil || errorMessage != nil else { return }
        beginFinishing()
    }

    /// `sources set <folders>` records the folders (keeping the excludes) without scanning or uploading;
    /// then the daemon is installed. A running daemon notices the change by itself.
    func runFinish() async {
        errorMessage = nil
        guard let runner else { errorMessage = "Can't find the Glaze engine (bzclient)"; return }
        let name = backupInUse ?? backupName
        do {
            finishStatus = "Looking through your folders…"
            let sources = try await runner.run(["--profile", name, "sources", "set"] + folders, timeout: CommandTimeout.medium)
            guard sources.succeeded else { errorMessage = sources.failureMessage; return }
            if installsService {
                finishStatus = isBackblaze ? "Starting background uploads…" : "Starting background backups…"
                let installer = DaemonInstaller(runner: runner, login: loginService, legacyPlist: legacyServicePlist)
                switch try await installer.start() {
                // Backups run either way; the menu says if macOS refused the app's own background item.
                case .started, .startedWithoutRegistration: break
                case .needsApproval: errorMessage = Strings.loginItemNeedsApproval; return
                case .failed(let text): errorMessage = text; return
                }
            }
        } catch {
            errorMessage = "Can't run bzclient: \(error.localizedDescription)"
            return
        }
        finishStatus = ""
        savedFolders = folders
        step = .done
        onFinished()
    }

    /// Back to a clean first step (sheet closed). Cancels a sign-in in progress. A key the user
    /// hasn't confirmed is NOT lost: the app holds it (`onRecoveryKeyHeld`) until it's confirmed.
    public func reset() {
        guard step != .finishing, !isTakingOver else { return }
        abortSession()
        clearTakeover()
        tookOver = false
        step = .welcome
        purpose = .setup
        intent = hasBackblazeApp ? .takeover : .backup
        isShowingNotBuilt = false
        choice = .backblaze
        password = ""; codeResent = false
        backupName = defaultName; displayName = ""; existingBackups = []; folderNotes = []
        serverURL = ""; email = ""
        folders = [NSHomeDirectory()]
        registration = nil; recoveryKey = nil; recoveryWarning = nil; recoveryConfirmed = false
        recoveryKeySaved = false; savedFolders = []; installsService = true
        errorMessage = nil; finishStatus = ""; finishTask = nil
        accessTask?.cancel(); accessTask = nil
        access = nil; openedPrivacySettings = false; restartedService = false; afterAccess = .close
    }

    // MARK: Fixtures (snapshots, previews)

    public static func fixture(step: Step, purpose: Purpose = .setup, choice: DestinationChoice = .glazeServer,
                               serverURL: String = "", email: String = "", password: String = "", answer: String = "",
                               folders: [String] = ["/Users/me"], recoveryKey: String? = nil,
                               recoveryConfirmed: Bool = false, recoveryKeySaved: Bool = false,
                               recoveryWarning: String? = nil, errorMessage: String? = nil, isBusy: Bool = false,
                               displayName: String = "", existingBackups: [BackupStatus] = [],
                               hasBackblazeApp: Bool = false,
                               takeoverFindings: Takeover.Findings? = nil, takeoverProblem: Takeover.Problem? = nil,
                               tookOver: Bool = false, access: FullDiskAccess.Report? = nil,
                               afterAccess: AfterAccess = .close, accessFlow: FullDiskAccess.Flow = .classic,
                               openedPrivacySettings: Bool = false, restartedService: Bool = false) -> SetupCoordinator {
        let c = SetupCoordinator(runner: nil, backupName: "Macbook", homeFolder: "/Users/me",
                                 hasBackblazeApp: hasBackblazeApp, accessFlow: accessFlow)
        c.access = access; c.afterAccess = afterAccess
        c.openedPrivacySettings = openedPrivacySettings; c.restartedService = restartedService
        c.step = step; c.purpose = purpose; c.choice = choice; c.serverURL = serverURL; c.email = email; c.answer = answer
        c.password = password
        c.folders = folders; c.recoveryKey = recoveryKey; c.recoveryConfirmed = recoveryConfirmed
        c.recoveryKeySaved = recoveryKeySaved; c.savedFolders = step == .done ? folders : []
        c.recoveryWarning = recoveryWarning
        c.displayName = displayName; c.existingBackups = existingBackups
        c.errorMessage = errorMessage; c.isBusy = isBusy
        c.takeoverFindings = takeoverFindings; c.takeoverProblem = takeoverProblem; c.tookOver = tookOver
        // Nothing is registered while signing in.
        switch step {
        case .welcome, .takeover, .signIn, .code: break
        default:
            c.registration = SigninRegistration(
                server: choice == .backblaze ? "production" : (serverURL.isEmpty ? "https://backup.example.com" : serverURL),
                destination: choice == .backblaze ? "backblaze" : "glaze")
        }
        return c
    }
}

/// One per run of the setup sheet.
extension SetupCoordinator: Identifiable {}
