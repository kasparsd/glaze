import Foundation
import os

/// Loggers for the app (subsystem `net.glaze.app`). Never pass recovery keys, passwords or tokens.
enum Log {
    static let subsystem = "net.glaze.app"
    static let status = Logger(subsystem: subsystem, category: "status")
    static let runner = Logger(subsystem: subsystem, category: "runner")
}

/// The failure of a command that did not run to completion.
public enum RunnerError: Error, Equatable, LocalizedError {
    case timedOut(seconds: TimeInterval)

    public var errorDescription: String? {
        switch self {
        case .timedOut(let s): return "bzclient did not finish within \(Int(s)) seconds"
        }
    }
}

public struct CommandResult: Equatable {
    public var stdout: String
    public var stderr: String
    public var exitCode: Int32
    public var succeeded: Bool { exitCode == 0 }

    public init(stdout: String, stderr: String, exitCode: Int32) {
        self.stdout = stdout; self.stderr = stderr; self.exitCode = exitCode
    }

    /// Message for the user when a command failed.
    public var failureMessage: String {
        let e = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
        return e.isEmpty ? "bzclient exited with code \(exitCode)" : e
    }
}

public protocol CommandRunning: Sendable {
    /// Runs bzclient with `arguments`. `timeout` is in seconds; nil means no limit. When the calling
    /// task is cancelled, or the timeout passes, the child is terminated (SIGTERM, then SIGKILL).
    func run(_ arguments: [String], timeout: TimeInterval?) async throws -> CommandResult
}

extension CommandRunning {
    /// For short commands (status, pause, service install): limited to `defaultTimeout`.
    public func run(_ arguments: [String]) async throws -> CommandResult {
        try await run(arguments, timeout: defaultCommandTimeout)
    }
}

/// Seconds a short command may take.
public let defaultCommandTimeout: TimeInterval = 30

/// Timeouts for commands that move data or wait on the network.
public enum CommandTimeout {
    /// Backups and restores take as long as the data needs: no limit.
    public static let none: TimeInterval? = nil
    /// Listings and folder changes that talk to the server or scan the disk.
    public static let medium: TimeInterval = 300
}

public struct BZClientRunner: CommandRunning {
    public let binary: URL
    /// Value for `BZCLIENT_DATA` (nil = inherit the environment / bzclient's default).
    public let dataDirectory: URL?
    public let baseEnvironment: [String: String]

    public init(binary: URL, dataDirectory: URL? = nil,
                environment: [String: String] = ProcessInfo.processInfo.environment) {
        self.binary = binary
        self.dataDirectory = dataDirectory
        self.baseEnvironment = environment
    }

    /// Locate the binary and build a runner, or nil if there is no bzclient.
    public static func discover(environment: [String: String] = ProcessInfo.processInfo.environment) -> BZClientRunner? {
        guard let url = locate(environment: environment) else { return nil }
        return BZClientRunner(binary: url, dataDirectory: nil, environment: environment)
    }

    // MARK: Locating

    /// Order: `GLAZE_BZCLIENT`, bundled `Contents/Resources/bzclient`, `target/{release,debug}/bzclient`
    /// above the working dir or executable (running from source), then `/usr/local/bin/bzclient`.
    public static func locate(
        environment: [String: String] = ProcessInfo.processInfo.environment,
        resourceURL: URL? = Bundle.main.resourceURL,
        searchRoots: [URL] = defaultSearchRoots(),
        fallbackPaths: [String] = ["/usr/local/bin/bzclient"],
        fileManager fm: FileManager = .default
    ) -> URL? {
        if let p = environment["GLAZE_BZCLIENT"], !p.isEmpty, fm.isExecutableFile(atPath: p) {
            return URL(fileURLWithPath: p)
        }
        if let r = resourceURL?.appendingPathComponent("bzclient"), fm.isExecutableFile(atPath: r.path) {
            return r
        }
        for root in searchRoots {
            var dir = root.standardizedFileURL
            for _ in 0..<10 {
                for profile in ["release", "debug"] {
                    let c = dir.appendingPathComponent("target/\(profile)/bzclient")
                    if fm.isExecutableFile(atPath: c.path) { return c }
                }
                let parent = dir.deletingLastPathComponent()
                if parent == dir { break }
                dir = parent
            }
        }
        for p in fallbackPaths where fm.isExecutableFile(atPath: p) { return URL(fileURLWithPath: p) }
        return nil
    }

    public static func defaultSearchRoots() -> [URL] {
        var roots = [URL(fileURLWithPath: FileManager.default.currentDirectoryPath)]
        if let exe = Bundle.main.executableURL { roots.append(exe.deletingLastPathComponent()) }
        return roots
    }

    /// `BZCLIENT_DATA` or `~/.bzclient`.
    public static func defaultDataDirectory(environment: [String: String] = ProcessInfo.processInfo.environment) -> URL {
        if let p = environment["BZCLIENT_DATA"], !p.isEmpty { return URL(fileURLWithPath: p) }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".bzclient")
    }

    public var effectiveDataDirectory: URL {
        dataDirectory ?? Self.defaultDataDirectory(environment: baseEnvironment)
    }

    // MARK: Running

    /// Seconds between SIGTERM and SIGKILL when a child is stopped.
    static let killGrace: TimeInterval = 2

    public func run(_ arguments: [String], timeout: TimeInterval?) async throws -> CommandResult {
        var env = baseEnvironment
        if let d = dataDirectory { env["BZCLIENT_DATA"] = d.path }
        let child = ChildProcess(binary: binary, arguments: arguments, environment: env)
        let command = Self.subcommand(arguments)
        let result: CommandResult = try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (cont: CheckedContinuation<CommandResult, Error>) in
                DispatchQueue.global(qos: .utility).async {
                    do { try child.start() } catch { cont.resume(throwing: error); return }
                    if let timeout {
                        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout) {
                            child.stop(timedOut: true, grace: Self.killGrace)
                        }
                    }
                    let (out, err, code) = child.collect()
                    if child.timedOut { cont.resume(throwing: RunnerError.timedOut(seconds: timeout ?? 0)); return }
                    if child.cancelled { cont.resume(throwing: CancellationError()); return }
                    cont.resume(returning: CommandResult(
                        stdout: String(decoding: out, as: UTF8.self),
                        stderr: String(decoding: err, as: UTF8.self),
                        exitCode: code))
                }
            }
        } onCancel: {
            child.stop(timedOut: false, grace: Self.killGrace)
        }
        if !result.succeeded {
            Log.runner.error("bzclient \(command, privacy: .public) exited with code \(result.exitCode)")
        }
        return result
    }

    /// The first word that is not an option or the value of `--profile`: for logs, never the arguments
    /// themselves (they can hold paths).
    static func subcommand(_ arguments: [String]) -> String {
        var skipNext = false
        for a in arguments {
            if skipNext { skipNext = false; continue }
            if a == "--profile" { skipNext = true; continue }
            if a.hasPrefix("-") { continue }
            return a
        }
        return "?"
    }
}

/// One child process that can be stopped from any thread.
private final class ChildProcess: @unchecked Sendable {
    private let lock = NSLock()
    private let process = Process()
    private let out = Pipe(), err = Pipe()
    private var _cancelled = false, _timedOut = false

    var cancelled: Bool { lock.lock(); defer { lock.unlock() }; return _cancelled }
    var timedOut: Bool { lock.lock(); defer { lock.unlock() }; return _timedOut }

    init(binary: URL, arguments: [String], environment: [String: String]) {
        process.executableURL = binary
        process.arguments = arguments
        process.environment = environment
        process.standardOutput = out
        process.standardError = err
        process.standardInput = FileHandle.nullDevice
    }

    func start() throws {
        lock.lock(); defer { lock.unlock() }
        if _cancelled { throw CancellationError() }
        try process.run()
    }

    /// SIGTERM now; SIGKILL after `grace` if it is still running.
    func stop(timedOut: Bool, grace: TimeInterval) {
        lock.lock()
        defer { lock.unlock() }
        if timedOut { _timedOut = true } else { _cancelled = true }
        guard process.isRunning else { return }
        process.terminate()
        let pid = process.processIdentifier
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + grace) { [self] in
            lock.lock(); defer { lock.unlock() }
            if process.isRunning { kill(pid, SIGKILL) }
        }
    }

    /// Reads both pipes to the end (stderr concurrently so a chatty child can't fill it and block),
    /// then waits for exit.
    func collect() -> (Data, Data, Int32) {
        let box = DataBox()
        let group = DispatchGroup()
        group.enter()
        DispatchQueue.global(qos: .utility).async {
            box.data = self.err.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        let outData = out.fileHandleForReading.readDataToEndOfFile()
        group.wait()
        process.waitUntilExit()
        return (outData, box.data, process.terminationStatus)
    }
}

private final class DataBox: @unchecked Sendable { var data = Data() }
