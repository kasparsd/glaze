import Foundation

/// Polls `bzclient status --all --json` and exposes the derived overall state.
/// Holds no backup logic: every action is a bzclient command.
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

    public let runner: CommandRunning?
    public let dataDirectory: URL
    public let pollInterval: TimeInterval
    public var now: () -> Date
    private var pollTask: Task<Void, Never>?
    private var isFixture = false

    public init(runner: CommandRunning?, dataDirectory: URL = BZClientRunner.defaultDataDirectory(),
                pollInterval: TimeInterval = 5, now: @escaping () -> Date = Date.init) {
        self.runner = runner
        self.dataDirectory = dataDirectory
        self.pollInterval = pollInterval
        self.now = now
        self.overall = .notSetUp
        if runner == nil { setError("Can't find the Glaze engine (bzclient)") }
    }

    /// Fixed state for previews and snapshots; never polls.
    public convenience init(report: StatusReport?, fetchError: String? = nil, now: @escaping () -> Date = Date.init) {
        self.init(runner: nil, now: now)
        self.isFixture = true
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
    /// Back Up Now / Pause only make sense when a backup exists and the daemon is up.
    public var canAct: Bool {
        switch overall {
        case .notSetUp, .daemonStopped: return false
        default: return (runner != nil || isFixture) && !isWorking
        }
    }

    /// Start Glaze Backups needs only the engine, not a running daemon.
    public var canStartService: Bool { (runner != nil || isFixture) && !isWorking }

    public func start() {
        guard pollTask == nil else { return }
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                await self?.refresh()
                let ns = UInt64((self?.pollInterval ?? 5) * 1_000_000_000)
                try? await Task.sleep(nanoseconds: ns)
            }
        }
    }

    public func stop() { pollTask?.cancel(); pollTask = nil }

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
                setError("Unexpected output from bzclient")
            }
        } catch {
            setError("Can't run bzclient: \(error.localizedDescription)")
        }
    }

    private func setError(_ text: String) {
        fetchError = text
        overall = OverallState.derive(report: report, fetchError: text)
    }

    // MARK: Actions

    /// `bzclient service install` with the bundled binary: (re)starts the background daemon.
    public func startService() async { await perform(["service", "install"], success: "Backups started") }

    public func backUpNow() async { await perform(["backup", "--all"], success: "Backup finished") }

    public func togglePause() async {
        await perform([isPaused ? "resume" : "pause"], success: isPaused ? "Backups resumed" : "Backups paused")
    }

    public func restore(path: String, to destination: String) async {
        await perform(["restore", path, "--to", destination], success: "Restored to \(destination)")
    }

    private func perform(_ args: [String], success: String) async {
        guard let runner else { return }
        isWorking = true
        message = nil
        defer { isWorking = false }
        do {
            let r = try await runner.run(args)
            message = r.succeeded ? Message(text: success, isError: false)
                                  : Message(text: r.failureMessage, isError: true)
        } catch {
            message = Message(text: "Can't run bzclient: \(error.localizedDescription)", isError: true)
        }
        await refresh()
    }
}
