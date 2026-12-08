import Foundation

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

public protocol CommandRunning {
    func run(_ arguments: [String]) async throws -> CommandResult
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

    public func run(_ arguments: [String]) async throws -> CommandResult {
        var env = baseEnvironment
        if let d = dataDirectory { env["BZCLIENT_DATA"] = d.path }
        let binary = self.binary
        return try await withCheckedThrowingContinuation { cont in
            DispatchQueue.global(qos: .utility).async {
                let p = Process()
                p.executableURL = binary
                p.arguments = arguments
                p.environment = env
                let out = Pipe(), err = Pipe()
                p.standardOutput = out
                p.standardError = err
                p.standardInput = FileHandle.nullDevice
                do { try p.run() } catch { cont.resume(throwing: error); return }

                // Drain stderr concurrently so a chatty child can't fill the pipe and block.
                let box = DataBox()
                let group = DispatchGroup()
                group.enter()
                DispatchQueue.global(qos: .utility).async {
                    box.data = err.fileHandleForReading.readDataToEndOfFile()
                    group.leave()
                }
                let outData = out.fileHandleForReading.readDataToEndOfFile()
                group.wait()
                p.waitUntilExit()
                cont.resume(returning: CommandResult(
                    stdout: String(decoding: outData, as: UTF8.self),
                    stderr: String(decoding: box.data, as: UTF8.self),
                    exitCode: p.terminationStatus))
            }
        }
    }
}

private final class DataBox: @unchecked Sendable { var data = Data() }
