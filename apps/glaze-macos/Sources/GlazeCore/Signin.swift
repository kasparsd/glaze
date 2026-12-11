import Foundation

/// What `bzclient signin --json` registered (docs/approach/macos-app.md, "Setup from the app").
public struct SigninRegistration: Equatable {
    public var backup: String?
    public var server: String?
    public var hguid: String?
    public var accountId: String?
    /// `glaze` | `backblaze`.
    public var destination: String?
    /// `ready` | `failed` | `unsupported`.
    public var recovery: String?
    public var recoveryError: String?
    /// Shown once, never written to disk.
    public var recoveryKey: String?

    public init(backup: String? = nil, server: String? = nil, hguid: String? = nil, accountId: String? = nil,
                destination: String? = nil, recovery: String? = nil, recoveryError: String? = nil,
                recoveryKey: String? = nil) {
        self.backup = backup; self.server = server; self.hguid = hguid; self.accountId = accountId
        self.destination = destination; self.recovery = recovery; self.recoveryError = recoveryError
        self.recoveryKey = recoveryKey
    }
}

public enum SigninEvent: Equatable {
    /// `type`: `password`, `totp`, `sms`, `email`, … (unknown types are passed through).
    case challenge(type: String)
    case error(message: String, retryable: Bool)
    case registered(SigninRegistration)

    /// Parses one stdout line. Unknown fields are ignored; unknown events and non-JSON lines give nil.
    public static func parse(line: String) -> SigninEvent? {
        let t = line.trimmingCharacters(in: .whitespacesAndNewlines)
        guard t.hasPrefix("{"), let data = t.data(using: .utf8),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let event = obj["event"] as? String else { return nil }
        func str(_ k: String) -> String? { obj[k] as? String }
        switch event {
        case "challenge":
            return .challenge(type: str("type") ?? "code")
        case "error":
            return .error(message: str("message") ?? "Sign-in failed", retryable: (obj["retryable"] as? Bool) ?? false)
        case "registered":
            return .registered(SigninRegistration(
                backup: str("backup"), server: str("server"), hguid: str("hguid"), accountId: str("account_id"),
                destination: str("destination"), recovery: str("recovery"), recoveryError: str("recovery_error"),
                recoveryKey: str("recovery_key")))
        default:
            return nil
        }
    }
}

/// One run of `bzclient [--profile <name>] signin --server <s> --email <e> --json`.
/// Events arrive on `events`; reply to a challenge with `answer(_:)`. The stream ends when the
/// process exits. A process that exits without `registered` or a fatal error yields a fatal error.
public final class SigninSession: @unchecked Sendable {
    public let events: AsyncStream<SigninEvent>
    private let continuation: AsyncStream<SigninEvent>.Continuation
    private let process = Process()
    private let stdinPipe = Pipe()
    private let lock = NSLock()
    private var finished = false
    private let binary: URL
    private let arguments: [String]
    private let environment: [String: String]

    public static func arguments(backup: String?, server: String, email: String, label: String? = nil) -> [String] {
        var a: [String] = []
        if let backup, !backup.isEmpty { a += ["--profile", backup] }
        a += ["signin", "--server", server, "--email", email, "--json"]
        // One argument, so a name that starts with "-" isn't read as an option.
        if let label, !label.isEmpty { a.append("--label=\(label)") }
        return a
    }

    public init(binary: URL, dataDirectory: URL? = nil,
                environment: [String: String] = ProcessInfo.processInfo.environment,
                backup: String?, server: String, email: String, label: String? = nil) {
        var env = environment
        if let d = dataDirectory { env["BZCLIENT_DATA"] = d.path }
        self.binary = binary
        self.environment = env
        self.arguments = Self.arguments(backup: backup, server: server, email: email, label: label)
        var c: AsyncStream<SigninEvent>.Continuation!
        self.events = AsyncStream { c = $0 }
        self.continuation = c
    }

    public func start() throws {
        signal(SIGPIPE, SIG_IGN) // answering a dead child must not kill the app
        process.executableURL = binary
        process.arguments = arguments
        process.environment = environment
        let out = Pipe(), err = Pipe()
        process.standardOutput = out
        process.standardError = err
        process.standardInput = stdinPipe
        do { try process.run() } catch { continuation.finish(); throw error }

        let errBox = StderrBox()
        let errDone = DispatchSemaphore(value: 0)
        DispatchQueue.global(qos: .userInitiated).async {
            errBox.data = err.fileHandleForReading.readDataToEndOfFile()
            errDone.signal()
        }
        DispatchQueue.global(qos: .userInitiated).async { [self] in
            var buffer = Data()
            var terminal = false
            func flush(_ line: Data) {
                guard let ev = SigninEvent.parse(line: String(decoding: line, as: UTF8.self)) else { return }
                switch ev {
                case .registered: terminal = true
                case .error(_, let retryable): if !retryable { terminal = true }
                case .challenge: break
                }
                continuation.yield(ev)
            }
            let h = out.fileHandleForReading
            while true {
                let chunk = h.availableData
                if chunk.isEmpty { break }
                buffer.append(chunk)
                while let nl = buffer.firstIndex(of: 0x0A) {
                    flush(buffer[buffer.startIndex..<nl])
                    buffer.removeSubrange(buffer.startIndex...nl)
                }
            }
            if !buffer.isEmpty { flush(buffer) }
            process.waitUntilExit()
            errDone.wait()
            if !terminal && !wasCancelled {
                let e = String(decoding: errBox.data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                let lastLine = e.split(separator: "\n").last.map(String.init)
                continuation.yield(.error(message: lastLine ?? "Sign-in ended unexpectedly (code \(process.terminationStatus))",
                                          retryable: false))
            }
            continuation.finish()
        }
    }

    private var wasCancelled: Bool { lock.lock(); defer { lock.unlock() }; return finished }

    /// Sends one line (the plain answer text) to the child's stdin.
    public func answer(_ text: String) {
        let line = text.replacingOccurrences(of: "\r", with: "").replacingOccurrences(of: "\n", with: "") + "\n"
        try? stdinPipe.fileHandleForWriting.write(contentsOf: Data(line.utf8))
    }

    /// Stop answering but let the process finish. For a sign-in whose last answer is already sent:
    /// it may have registered the backup, and `registered` carries the only copy of the recovery key.
    /// If it needs another answer, the closed stdin ends it.
    public func abandon() {
        lock.lock(); finished = true; lock.unlock()
        try? stdinPipe.fileHandleForWriting.close()
    }

    public func cancel() {
        lock.lock(); finished = true; lock.unlock()
        try? stdinPipe.fileHandleForWriting.close()
        if process.isRunning { process.terminate() }
    }
}

private final class StderrBox: @unchecked Sendable { var data = Data() }
