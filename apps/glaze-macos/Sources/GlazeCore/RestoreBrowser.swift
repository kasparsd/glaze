import Foundation

// The "Restore Files" window's engine-facing half. Everything here is a view of
// `bzclient --profile N ls --under <dir> --json` plus `bzclient --profile N restore <path> --to <dest>
// [--version <uploaded_at>]`; the app keeps no catalog of its own.

public struct RestoreVersion: Equatable, Hashable, Sendable {
    /// Epoch seconds; the value `restore --version` takes.
    public var uploadedAt: Double
    public var size: Int64
    public init(uploadedAt: Double, size: Int64) { self.uploadedAt = uploadedAt; self.size = size }
    public var date: Date { Date(timeIntervalSince1970: uploadedAt) }
}

/// One entry of `ls --json`.
public struct RestorableFile: Equatable, Identifiable, Sendable {
    public var path: String
    public var size: Int64
    public var mtime: Double?
    public var existsLocally: Bool
    /// `uploaded` | `pending` | `rejected`.
    public var state: String
    /// Newest first.
    public var versions: [RestoreVersion]

    public init(path: String, size: Int64 = 0, mtime: Double? = nil, existsLocally: Bool = true,
                state: String = "uploaded", versions: [RestoreVersion] = []) {
        self.path = path; self.size = size; self.mtime = mtime; self.existsLocally = existsLocally
        self.state = state; self.versions = versions.sorted { $0.uploadedAt > $1.uploadedAt }
    }

    public var id: String { path }
    public var name: String { (path as NSString).lastPathComponent }
    public var parent: String { (path as NSString).deletingLastPathComponent }
    /// Deleted from the Mac since it was backed up (the backup still has it).
    public var isDeleted: Bool { !existsLocally }
    /// Only a file with an uploaded version can come back.
    public var canRestore: Bool { !versions.isEmpty }
    public var modified: Date? { mtime.map { Date(timeIntervalSince1970: $0) } }
}

public struct RestoreFailure: Error, Equatable, LocalizedError {
    public var message: String
    public init(_ message: String) { self.message = message }
    public var errorDescription: String? { message }
}

/// Where restorable files come from. The app uses `RunnerRestoreCatalog`; tests use a fake.
public protocol RestoreCatalog: Sendable {
    /// Everything restorable at or under `directory` (recursively), as the engine lists it.
    func files(backup: String, under directory: String) async throws -> [RestorableFile]
}

public struct RunnerRestoreCatalog: RestoreCatalog {
    let runner: CommandRunning
    public init(runner: CommandRunning) { self.runner = runner }

    public func files(backup: String, under directory: String) async throws -> [RestorableFile] {
        let r: CommandResult
        do { r = try await runner.run(["--profile", backup, "ls", "--under", directory, "--json"], timeout: CommandTimeout.medium) }
        catch { throw RestoreFailure("Can't run bzclient: \(error.localizedDescription)") }
        guard r.succeeded else { throw RestoreFailure(r.failureMessage) }
        guard let files = Self.decode(r.stdout) else { throw RestoreFailure("Unexpected output from bzclient") }
        return files
    }

    private struct Payload: Decodable {
        struct Version: Decodable { var uploadedAt: Double?; var size: Int64? }
        struct Entry: Decodable {
            var path: String
            var size: Int64?
            var mtime: Double?
            var existsLocally: Bool?
            var state: String?
            var versions: [Version]?
        }
        var files: [Entry]?
    }

    /// Lenient: missing optional fields get defaults and unknown ones are ignored.
    static func decode(_ stdout: String) -> [RestorableFile]? {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        guard let p = try? d.decode(Payload.self, from: Data(stdout.utf8)), let entries = p.files else { return nil }
        return entries.map { e in
            RestorableFile(path: e.path, size: e.size ?? 0, mtime: e.mtime, existsLocally: e.existsLocally ?? true,
                           state: e.state ?? "uploaded",
                           versions: (e.versions ?? []).compactMap { v in
                               v.uploadedAt.map { RestoreVersion(uploadedAt: $0, size: v.size ?? 0) } })
        }
    }
}

/// Where a restored copy goes. `restore --to` needs a path that doesn't exist yet, so this picks
/// a name that is free in the chosen folder and never overwrites anything.
public enum RestoreDestination {
    public static func defaultFolder(downloads: URL? = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first,
                                     home: URL = URL(fileURLWithPath: NSHomeDirectory())) -> URL {
        (downloads ?? home.appendingPathComponent("Downloads")).appendingPathComponent("Restored from Glaze", isDirectory: true)
    }

    /// "report.pdf" -> "report.pdf", or "report 2.pdf" if taken. An older version is named for its
    /// date, "report (2026-12-03 14.02).pdf", so it can't be mistaken for the latest.
    public static func target(in folder: URL, fileName: String, olderVersion: Date? = nil,
                              timeZone: TimeZone = Strings.displayTimeZone,
                              exists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }) -> URL {
        let ns = fileName as NSString
        var stem = ns.deletingPathExtension, ext = ns.pathExtension
        if stem.isEmpty { stem = fileName; ext = "" } // ".bashrc"
        if let d = olderVersion {
            let f = DateFormatter()
            f.locale = Locale(identifier: "en_US_POSIX"); f.timeZone = timeZone
            f.dateFormat = "yyyy-MM-dd HH.mm"
            stem += " (\(f.string(from: d)))"
        }
        func name(_ n: Int) -> String {
            let s = n == 1 ? stem : "\(stem) \(n)"
            return ext.isEmpty ? s : "\(s).\(ext)"
        }
        var n = 1
        while exists(folder.appendingPathComponent(name(n)).path) { n += 1 }
        return folder.appendingPathComponent(name(n))
    }
}

/// State of the Restore Files window: which backup, which folder, what's listed, what's selected.
@MainActor
public final class RestoreBrowserModel: ObservableObject {
    public struct Row: Identifiable, Equatable {
        public enum Kind: Equatable {
            case folder(fileCount: Int)
            case file(RestorableFile)
        }
        public var id: String { path }
        public var path: String
        public var name: String
        /// Where it lives: shown under the name in search results.
        public var parent: String?
        public var kind: Kind
        /// Deleted from the Mac. For a folder: everything in it is.
        public var isDeleted: Bool
        public var isFolder: Bool { if case .folder = kind { return true } else { return false } }
        public var file: RestorableFile? { if case .file(let f) = kind { return f } else { return nil } }
        /// For sorting by column. Folders have no date and sort by how much is in them.
        public var sortDate: Date { file?.modified ?? .distantPast }
        public var sortSize: Int64 {
            switch kind {
            case .folder(let n): return Int64(n)
            case .file(let f): return f.size
            }
        }
    }

    public struct Outcome: Equatable {
        public var text: String
        public var isError: Bool
        /// The restored copy, for "Show in Finder".
        public var restoredURL: URL?
        public init(text: String, isError: Bool, restoredURL: URL? = nil) {
            self.text = text; self.isError = isError; self.restoredURL = restoredURL
        }
    }

    public typealias RestoreAction = @MainActor (_ backup: String, _ path: String, _ destination: String,
                                                 _ version: Double?) async -> StatusStore.Message?

    @Published public private(set) var backupNames: [String] = []
    @Published public private(set) var backup = ""
    @Published public private(set) var roots: [String] = []
    /// nil: the top, listing the backed-up folders (only when there are several).
    @Published public private(set) var folder: String?
    @Published public var search = "" { didSet { if search != oldValue { searchChanged() } } }
    @Published public private(set) var rows: [Row] = []
    /// The column headings clicked. Empty: folders first, then files, by name.
    @Published public var sortOrder: [KeyPathComparator<Row>] = []
    public var sortedRows: [Row] { sortOrder.isEmpty ? rows : rows.sorted(using: sortOrder) }
    @Published public var selection: String? { didSet { if selection != oldValue { selectedVersion = nil } } }
    /// nil means the latest.
    @Published public var selectedVersion: Double?
    @Published public private(set) var isLoading = false
    @Published public private(set) var loadError: String?
    @Published public var destinationFolder: URL
    @Published public private(set) var isRestoring = false
    @Published public private(set) var outcome: Outcome?

    private let catalog: RestoreCatalog?
    private let restoreAction: RestoreAction
    private let home: String
    private var cache: [String: [RestorableFile]] = [:]
    private var loadTask: Task<Void, Never>?
    private var generation = 0

    public init(catalog: RestoreCatalog?, restore: @escaping RestoreAction,
                destinationFolder: URL = RestoreDestination.defaultFolder(), home: String = NSHomeDirectory()) {
        self.catalog = catalog; self.restoreAction = restore
        self.destinationFolder = destinationFolder; self.home = home
    }

    /// Fixed state for snapshots and previews; nothing is loaded.
    public static func fixture(backups: [BackupStatus], folder: String?, files: [RestorableFile], search: String = "",
                               selection: String? = nil, selectedVersion: Double? = nil,
                               destination: URL = RestoreDestination.defaultFolder(downloads: URL(fileURLWithPath: "/Users/me/Downloads"), home: URL(fileURLWithPath: "/Users/me")),
                               outcome: Outcome? = nil, home: String = "/Users/me") -> RestoreBrowserModel {
        let m = RestoreBrowserModel(catalog: nil, restore: { _, _, _, _ in nil }, destinationFolder: destination, home: home)
        m.configure(backups: backups, load: false)
        m.folder = folder
        if let folder { m.cache[folder] = files } else { for r in m.roots { m.cache[r] = files.filter { CanonicalPath.contains(root: r, path: $0.path) } } }
        m.search = search
        m.rebuild()
        m.selection = selection
        m.selectedVersion = selectedVersion
        m.outcome = outcome
        return m
    }

    // MARK: Backups

    /// Glaze backups that can restore, and their folders. Safe to call again whenever the status changes:
    /// the current backup, folder and selection survive if they still exist.
    public func configure(backups: [BackupStatus], load: Bool = true) {
        let usable = backups.filter { $0.isRegistered && !$0.isBackblaze }
        let names = usable.map(\.name)
        let newRoots = { (name: String) -> [String] in
            usable.first { $0.name == name }?.sources.map(CanonicalPath.canonical) ?? []
        }
        backupNames = names
        if !names.contains(backup) {
            backup = names.first ?? ""
            roots = newRoots(backup)
            restart(load: load)
        } else if roots != newRoots(backup) {
            roots = newRoots(backup)
            restart(load: load)
        }
    }

    /// Switch backup (the toolbar picker).
    public func choose(backup name: String, backups: [BackupStatus]) {
        guard name != backup, backupNames.contains(name) else { return }
        backup = name
        roots = backups.first { $0.name == name }?.sources.map(CanonicalPath.canonical) ?? []
        restart(load: true)
    }

    /// Back to the start of the current backup: one backed-up folder opens straight away, several show a list.
    private func restart(load: Bool) {
        cache = [:]; selection = nil; search = ""; outcome = nil; loadError = nil
        backStack = []; forwardStack = []
        folder = roots.count == 1 ? roots[0] : nil
        rebuild()
        if load { loadIfNeeded() }
    }

    // MARK: Navigation

    /// What to call the current place.
    public var title: String {
        guard let folder else { return "Restore Files" }
        return displayName(folder)
    }

    public func open(_ path: String) { visit(path) }

    /// The list of backed-up folders (several folders only).
    public func openTop() {
        guard roots.count > 1 else { return }
        visit(nil)
    }

    /// Places visited before this one and left with Back, most recent last. nil is the top.
    private var backStack: [String?] = []
    private var forwardStack: [String?] = []
    public var canGoBack: Bool { !backStack.isEmpty }
    public var canGoForward: Bool { !forwardStack.isEmpty }

    private func visit(_ place: String?) {
        if place != folder {
            backStack.append(folder)
            forwardStack = []
        }
        show(place)
    }

    /// Back retraces the person's steps (HIG: Toolbars), wherever they came from.
    public func goBack() {
        guard let previous = backStack.popLast() else { return }
        forwardStack.append(folder)
        show(previous)
    }

    public func goForward() {
        guard let next = forwardStack.popLast() else { return }
        backStack.append(folder)
        show(next)
    }

    private func show(_ place: String?) {
        folder = place; search = ""; selection = nil; outcome = nil
        rebuild(); loadIfNeeded()
    }

    /// Drop what was loaded and ask the engine again.
    public func reload() {
        cache = [:]; loadError = nil
        rebuild(); loadIfNeeded()
    }

    public func displayName(_ path: String) -> String {
        path == home ? "Home folder" : ((path as NSString).lastPathComponent.isEmpty ? path : (path as NSString).lastPathComponent)
    }

    // MARK: Loading

    private func scopes() -> [String] {
        if let folder { return [folder] }
        return search.isEmpty ? [] : roots
    }

    /// A listing of `dir` is also one of everything below it: reuse the closest loaded ancestor.
    private func cached(_ dir: String) -> [RestorableFile]? {
        var best: (key: String, files: [RestorableFile])?
        for (k, v) in cache where CanonicalPath.contains(root: k, path: dir) {
            if best == nil || k.count < best!.key.count { best = (k, v) }
        }
        return best?.files
    }

    private func loadIfNeeded() {
        guard let catalog else { return }
        let missing = scopes().filter { cached($0) == nil }
        guard !missing.isEmpty else { isLoading = false; return }
        loadTask?.cancel()
        generation += 1
        let gen = generation, name = backup
        isLoading = true; loadError = nil
        loadTask = Task { [weak self] in
            var results: [(String, [RestorableFile])] = []
            var failure: String?
            for dir in missing {
                do { results.append((dir, try await catalog.files(backup: name, under: dir))) }
                catch { failure = (error as? RestoreFailure)?.message ?? error.localizedDescription; break }
            }
            guard let self, !Task.isCancelled, self.generation == gen, self.backup == name else { return }
            for (dir, files) in results { self.cache[dir] = files }
            self.loadError = failure
            self.isLoading = false
            self.rebuild()
        }
    }

    /// Wait for the load in flight (tests).
    public func waitForLoad() async { await loadTask?.value }

    private func searchChanged() {
        selection = nil
        rebuild(); loadIfNeeded()
    }

    // MARK: Rows

    private static let rowLimit = 500

    func rebuild() {
        let query = search.trimmingCharacters(in: .whitespaces)
        if folder == nil && query.isEmpty {
            rows = roots.map { r in
                let files = cached(r) ?? []
                return Row(path: r, name: displayName(r), parent: nil, kind: .folder(fileCount: files.count),
                           isDeleted: false)
            }
            return
        }
        let scope = scopes()
        var files: [RestorableFile] = []
        var seen = Set<String>()
        for dir in scope {
            guard let listing = cached(dir) else { continue }
            for f in listing where CanonicalPath.contains(root: dir, path: f.path) && f.path != dir && seen.insert(f.path).inserted {
                files.append(f)
            }
        }
        if !query.isEmpty {
            let hits = files.filter { $0.name.range(of: query, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
            rows = hits.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
                .prefix(Self.rowLimit)
                .map { Row(path: $0.path, name: $0.name, parent: displayName($0.parent), kind: .file($0), isDeleted: $0.isDeleted) }
            return
        }
        guard let folder else { return }
        var folders: [String: (count: Int, live: Bool)] = [:]
        var direct: [Row] = []
        let prefix = folder == "/" ? "/" : folder + "/"
        for f in files {
            let rel = String(f.path.dropFirst(prefix.count))
            if let slash = rel.firstIndex(of: "/") {
                let name = String(rel[..<slash])
                var e = folders[name] ?? (0, false)
                e.count += 1; e.live = e.live || !f.isDeleted
                folders[name] = e
            } else {
                direct.append(Row(path: f.path, name: f.name, parent: nil, kind: .file(f), isDeleted: f.isDeleted))
            }
        }
        let folderRows = folders.map { name, e in
            Row(path: prefix + name, name: name, parent: nil, kind: .folder(fileCount: e.count), isDeleted: !e.live)
        }
        let order: (Row, Row) -> Bool = { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        rows = folderRows.sorted(by: order) + direct.sorted(by: order)
    }

    /// "~/Downloads/Restored from Glaze".
    public var destinationDisplay: String { Strings.folderDisplay(destinationFolder.path, home: home) }

    public var isSearching: Bool { !search.trimmingCharacters(in: .whitespaces).isEmpty }

    // MARK: Selection and restore

    public var selectedFile: RestorableFile? {
        guard let selection else { return nil }
        return rows.first { $0.id == selection }?.file
    }

    /// The version the Restore button will bring back.
    public var chosenVersion: RestoreVersion? {
        guard let f = selectedFile else { return nil }
        if let v = selectedVersion, let hit = f.versions.first(where: { $0.uploadedAt == v }) { return hit }
        return f.versions.first
    }

    public var canRestore: Bool { selectedFile?.canRestore == true && !isRestoring && !backup.isEmpty }

    /// Restore the selected file (and version) into `destinationFolder`. Never overwrites: a taken name gets a number.
    public func restoreSelected() async {
        guard canRestore, let file = selectedFile, let version = chosenVersion else { return }
        let isLatest = version == file.versions.first
        isRestoring = true; outcome = nil
        defer { isRestoring = false }
        do {
            try FileManager.default.createDirectory(at: destinationFolder, withIntermediateDirectories: true)
        } catch {
            outcome = Outcome(text: "Couldn't create “\(destinationFolder.lastPathComponent)”: \(error.localizedDescription)", isError: true)
            return
        }
        let target = RestoreDestination.target(in: destinationFolder, fileName: file.name,
                                               olderVersion: isLatest ? nil : version.date)
        let result = await restoreAction(backup, file.path, target.path, isLatest ? nil : version.uploadedAt)
        if let result, result.isError {
            outcome = Outcome(text: result.text, isError: true)
        } else {
            outcome = Outcome(text: "Restored “\(target.lastPathComponent)”",
                              isError: false, restoredURL: target)
        }
    }
}
