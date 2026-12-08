import Foundation

/// The setup flow: destination → email → challenges → folders → recovery key → finishing → done.
/// Holds no backup logic: sign-in, the folder scan and the service install are all bzclient commands.
@MainActor
public final class SetupCoordinator: ObservableObject {
    public enum Step: Equatable {
        case destination
        case email
        case challenge(String)
        case folders
        case recoveryKey
        case finishing
        case done
    }

    public enum DestinationChoice: Equatable { case glazeServer, backblaze }

    @Published public private(set) var step: Step = .destination
    @Published public var choice: DestinationChoice = .glazeServer
    @Published public var serverURL = ""
    @Published public var email = ""
    @Published public var backupName: String
    /// The text field for the current challenge (password or code).
    @Published public var answer = ""
    @Published public private(set) var folders: [String]
    @Published public private(set) var recoveryKey: String?
    @Published public var recoveryConfirmed = false
    /// Shown on the current step; the user stays on that step.
    @Published public private(set) var errorMessage: String?
    @Published public private(set) var isBusy = false
    @Published public private(set) var registration: SigninRegistration?
    /// What the finishing step is doing, for display.
    @Published public private(set) var finishStatus = ""

    public let runner: BZClientRunner?
    public private(set) var finishTask: Task<Void, Never>?
    public var onFinished: () -> Void = {}
    private var session: SigninSession?
    private var sessionTask: Task<Void, Never>?

    public init(runner: BZClientRunner?, backupName: String = SetupCoordinator.defaultBackupName(),
                homeFolder: String = NSHomeDirectory()) {
        self.runner = runner
        self.backupName = backupName
        self.folders = [homeFolder]
    }

    public static func live(store: StatusStore) -> SetupCoordinator {
        let c = SetupCoordinator(runner: BZClientRunner.discover())
        c.onFinished = { Task { await store.refresh() } }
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
    public var canContinueDestination: Bool { serverArgument != nil }
    public var canSubmitEmail: Bool { Self.looksLikeEmail(email) && !isBusy }
    public var canSubmitAnswer: Bool { !answer.isEmpty && !isBusy }
    public var canContinueRecovery: Bool { recoveryConfirmed }

    // MARK: Steps

    public func continueFromDestination() {
        guard canContinueDestination else {
            errorMessage = "Enter the address of your Glaze server, starting with https://"
            return
        }
        errorMessage = nil
        step = .email
    }

    public func back() {
        guard !isBusy || step != .email else { return }
        switch step {
        case .email: errorMessage = nil; step = .destination
        case .challenge: abortSession(); errorMessage = nil; step = .email
        default: break
        }
    }

    public func submitEmail() {
        guard canSubmitEmail, let server = serverArgument else { return }
        guard let runner else { errorMessage = "Can't find the Glaze engine (bzclient)"; return }
        errorMessage = nil
        isBusy = true
        let s = SigninSession(binary: runner.binary, dataDirectory: runner.dataDirectory,
                              environment: runner.baseEnvironment,
                              backup: backupName, server: server,
                              email: email.trimmingCharacters(in: .whitespacesAndNewlines))
        do { try s.start() } catch {
            isBusy = false
            errorMessage = "Can't run bzclient: \(error.localizedDescription)"
            return
        }
        session = s
        sessionTask = Task { [weak self] in
            for await ev in s.events { self?.handle(ev, from: s) }
        }
    }

    public func submitAnswer() {
        guard canSubmitAnswer, case .challenge = step, let session else { return }
        errorMessage = nil
        isBusy = true
        session.answer(answer)
        answer = ""
    }

    func handle(_ event: SigninEvent, from s: SigninSession) {
        guard s === session else { return }
        switch event {
        case .challenge(let type):
            isBusy = false
            step = .challenge(type)
        case .error(let message, let retryable):
            isBusy = false
            errorMessage = Strings.friendlySigninError(message)
            if !retryable {
                // Fatal: the process is gone. Back to the email step to try again.
                session = nil
                answer = ""
                step = .email
            }
        case .registered(let reg):
            session = nil
            isBusy = false
            registration = reg
            recoveryKey = (reg.recovery == "ready") ? reg.recoveryKey : nil
            recoveryConfirmed = false
            answer = ""
            errorMessage = nil
            step = .folders
        }
    }

    private func abortSession() {
        session?.cancel()
        session = nil
        sessionTask?.cancel()
        isBusy = false
        answer = ""
    }

    // MARK: Folders

    public func addFolders(_ paths: [String]) {
        for p in paths where !folders.contains(p) { folders.append(p) }
    }

    public func removeFolder(_ path: String) { folders.removeAll { $0 == path } }

    public func continueFromFolders() {
        guard !folders.isEmpty else { errorMessage = "Choose at least one folder to back up."; return }
        errorMessage = nil
        if recoveryKey != nil { step = .recoveryKey } else { beginFinishing() }
    }

    /// False (and no step change) until the user confirmed they saved the key.
    @discardableResult
    public func continueFromRecoveryKey() -> Bool {
        guard recoveryConfirmed else { return false }
        beginFinishing()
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

    /// `backup --dry-run <folders>` records the folders without uploading; then the daemon is installed.
    func runFinish() async {
        errorMessage = nil
        guard let runner else { errorMessage = "Can't find the Glaze engine (bzclient)"; return }
        let name = registration?.backup ?? backupName
        do {
            finishStatus = "Looking through your folders…"
            let dry = try await runner.run(["--backup", name, "backup", "--dry-run"] + folders)
            guard dry.succeeded else { errorMessage = dry.failureMessage; return }
            finishStatus = "Starting background backups…"
            let svc = try await runner.run(["service", "install"])
            guard svc.succeeded else { errorMessage = svc.failureMessage; return }
        } catch {
            errorMessage = "Can't run bzclient: \(error.localizedDescription)"
            return
        }
        finishStatus = ""
        recoveryKey = nil // shown once; don't keep it around
        step = .done
        onFinished()
    }

    /// Back to a clean first step (window closed). Cancels a sign-in in progress.
    public func reset() {
        guard step != .finishing else { return }
        abortSession()
        step = .destination
        choice = .glazeServer
        serverURL = ""; email = ""
        folders = [NSHomeDirectory()]
        registration = nil; recoveryKey = nil; recoveryConfirmed = false
        errorMessage = nil; finishStatus = ""; finishTask = nil
    }

    // MARK: Fixtures (snapshots, previews)

    public static func fixture(step: Step, choice: DestinationChoice = .glazeServer, serverURL: String = "",
                               email: String = "", answer: String = "", folders: [String] = ["/Users/me"],
                               recoveryKey: String? = nil, recoveryConfirmed: Bool = false,
                               errorMessage: String? = nil, isBusy: Bool = false) -> SetupCoordinator {
        let c = SetupCoordinator(runner: nil, backupName: "Macbook", homeFolder: "/Users/me")
        c.step = step; c.choice = choice; c.serverURL = serverURL; c.email = email; c.answer = answer
        c.folders = folders; c.recoveryKey = recoveryKey; c.recoveryConfirmed = recoveryConfirmed
        c.errorMessage = errorMessage; c.isBusy = isBusy
        c.registration = SigninRegistration(destination: choice == .backblaze ? "backblaze" : "glaze")
        return c
    }
}
