import XCTest
@testable import GlazeCore

/// A catalog that answers from a table and remembers what it was asked.
// Test double used from one test at a time; the lock-free mutable state is deliberate.
final class FakeCatalog: RestoreCatalog, @unchecked Sendable {
    var byBackup: [String: [RestorableFile]]
    var failure: String?
    private(set) var calls: [String] = []
    init(_ files: [String: [RestorableFile]], failure: String? = nil) { byBackup = files; self.failure = failure }

    func files(backup: String, under directory: String) async throws -> [RestorableFile] {
        calls.append("\(backup):\(directory)")
        if let failure { throw RestoreFailure(failure) }
        return (byBackup[backup] ?? []).filter { CanonicalPath.contains(root: directory, path: $0.path) }
    }
}

@MainActor
final class RestoreBrowserTests: XCTestCase {
    var tmp: URL!
    override func setUpWithError() throws {
        Strings.displayLocale = Locale(identifier: "en_US")
        Strings.displayTimeZone = TimeZone(identifier: "UTC")!
        tmp = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-rb-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: tmp) }

    func v(_ at: Double, _ size: Int64 = 100) -> RestoreVersion { RestoreVersion(uploadedAt: at, size: size) }
    func f(_ path: String, deleted: Bool = false, versions: [RestoreVersion]? = nil, state: String = "uploaded") -> RestorableFile {
        RestorableFile(path: path, size: 100, mtime: 1_765_000_000, existsLocally: !deleted, state: state,
                       versions: versions ?? [v(1_765_203_600)])
    }
    let home = "/Users/me"
    func backup(_ name: String = "Mac", sources: [String] = ["/Users/me"], dest: String = "glaze") -> BackupStatus {
        BackupStatus(name: name, destination: dest, sources: sources)
    }

    var tree: [RestorableFile] {
        [f("/Users/me/Documents/a.txt"),
         f("/Users/me/Documents/Taxes/2025.pdf", deleted: true),
         f("/Users/me/Documents/Taxes/2024.pdf"),
         f("/Users/me/Pictures/holiday.jpg"),
         f("/Users/me/readme.md"),
         f("/Users/me/new.txt", versions: [], state: "pending")]
    }

    func model(_ catalog: FakeCatalog, backups: [BackupStatus]? = nil,
               restore: @escaping RestoreBrowserModel.RestoreAction = { _, _, _, _ in nil }) -> RestoreBrowserModel {
        let m = RestoreBrowserModel(catalog: catalog, restore: restore,
                                    destinationFolder: tmp.appendingPathComponent("Restored from Glaze"), home: home)
        m.configure(backups: backups ?? [backup()])
        return m
    }

    // MARK: Browsing

    func testOneBackedUpFolderOpensStraightAwayAndListsFoldersThenFiles() async {
        let cat = FakeCatalog(["Mac": tree])
        let m = model(cat)
        await m.waitForLoad()
        XCTAssertEqual(cat.calls, ["Mac:/Users/me"])
        XCTAssertEqual(m.folder, "/Users/me")
        XCTAssertEqual(m.title, "Home folder")
        XCTAssertEqual(m.rows.map(\.name), ["Documents", "Pictures", "new.txt", "readme.md"], "folders first, then files, by name")
        XCTAssertEqual(m.rows[0].kind, .folder(fileCount: 3))
        XCTAssertFalse(m.canGoBack, "nowhere visited yet")
    }

    func testOpeningASubfolderReusesTheListingAlreadyLoaded() async {
        let cat = FakeCatalog(["Mac": tree])
        let m = model(cat)
        await m.waitForLoad()
        m.open("/Users/me/Documents")
        await m.waitForLoad()
        XCTAssertEqual(cat.calls, ["Mac:/Users/me"], "one `ls`: the parent's listing already covers the child")
        XCTAssertEqual(m.rows.map(\.name), ["Taxes", "a.txt"])
        XCTAssertTrue(m.canGoBack)
        m.open("/Users/me/Documents/Taxes")
        XCTAssertEqual(m.rows.map(\.name), ["2024.pdf", "2025.pdf"])
        m.goBack(); m.goBack()
        XCTAssertEqual(m.folder, "/Users/me")
        XCTAssertFalse(m.canGoBack)
        m.goForward()
        XCTAssertEqual(m.folder, "/Users/me/Documents")
        XCTAssertTrue(m.canGoForward)
    }

    func testDeletedFilesAreFlaggedAndAFolderOfOnlyDeletedFilesToo() async {
        let cat = FakeCatalog(["Mac": [f("/Users/me/Old/x.txt", deleted: true), f("/Users/me/Old/y.txt", deleted: true),
                                       f("/Users/me/Mixed/z.txt", deleted: true), f("/Users/me/Mixed/w.txt")]])
        let m = model(cat)
        await m.waitForLoad()
        XCTAssertEqual(m.rows.map { "\($0.name):\($0.isDeleted)" }, ["Mixed:false", "Old:true"])
        m.open("/Users/me/Mixed")
        XCTAssertEqual(m.rows.map { "\($0.name):\($0.isDeleted)" }, ["w.txt:false", "z.txt:true"])
    }

    func testSeveralBackedUpFoldersShowAListAndLoadOnDemand() async {
        let ssd = "/Volumes/Photos SSD"
        let cat = FakeCatalog(["Mac": tree + [f(ssd + "/trip/1.jpg")]])
        let m = model(cat, backups: [backup(sources: ["/Users/me", ssd])])
        await m.waitForLoad()
        XCTAssertNil(m.folder)
        XCTAssertEqual(m.title, "Restore Files")
        XCTAssertEqual(m.rows.map(\.name), ["Home folder", "Photos SSD"])
        XCTAssertTrue(cat.calls.isEmpty, "nothing is listed until a folder is opened")
        m.open(ssd)
        await m.waitForLoad()
        XCTAssertEqual(cat.calls, ["Mac:/Volumes/Photos SSD"])
        XCTAssertEqual(m.rows.map(\.name), ["trip"])
        XCTAssertTrue(m.canGoBack)
        m.goBack()
        XCTAssertNil(m.folder, "back to the list of folders")
    }

    func testBackRetracesStepsRatherThanGoingUp() async {
        let cat = FakeCatalog(["Mac": tree])
        let m = model(cat)
        await m.waitForLoad()
        m.open("/Users/me/Documents/Taxes")
        m.open("/Users/me/Pictures")
        m.goBack()
        XCTAssertEqual(m.folder, "/Users/me/Documents/Taxes", "where they came from, not the enclosing folder")
        m.open("/Users/me/Documents")
        XCTAssertFalse(m.canGoForward, "going somewhere new forgets the way forward")
    }

    func testClickingAColumnHeadingSorts() async {
        let cat = FakeCatalog(["Mac": tree])
        let m = model(cat)
        await m.waitForLoad()
        XCTAssertEqual(m.sortedRows.map(\.name), ["Documents", "Pictures", "new.txt", "readme.md"], "unsorted: folders first")
        m.sortOrder = [KeyPathComparator(\RestoreBrowserModel.Row.name, order: .reverse)]
        XCTAssertEqual(m.sortedRows.map(\.name), ["readme.md", "Pictures", "new.txt", "Documents"])
        m.sortOrder = [KeyPathComparator(\RestoreBrowserModel.Row.sortSize)]
        XCTAssertEqual(m.sortedRows.map(\.sortSize), m.rows.map(\.sortSize).sorted())
    }

    // MARK: Search

    func testSearchByNameLooksThroughTheFolderAndTheFoldersInsideIt() async {
        let cat = FakeCatalog(["Mac": tree])
        let m = model(cat)
        await m.waitForLoad()
        m.search = "PDF"
        XCTAssertEqual(m.rows.map(\.name), ["2024.pdf", "2025.pdf"], "case-insensitive, flat")
        XCTAssertEqual(m.rows.map(\.parent), ["Taxes", "Taxes"], "search results say where they live")
        XCTAssertEqual(m.rows.map(\.isDeleted), [false, true])
        m.search = "zzz"
        XCTAssertTrue(m.rows.isEmpty)
        XCTAssertTrue(m.isSearching)
        m.search = ""
        XCTAssertEqual(m.rows.count, 4, "clearing the search brings the folder back")
    }

    func testSearchInASubfolderStaysInThatFolder() async {
        let cat = FakeCatalog(["Mac": tree])
        let m = model(cat)
        await m.waitForLoad()
        m.open("/Users/me/Documents")
        m.search = "jpg"
        XCTAssertTrue(m.rows.isEmpty, "holiday.jpg is in Pictures")
        m.search = "txt"
        XCTAssertEqual(m.rows.map(\.name), ["a.txt"])
    }

    func testSearchAtTheTopLoadsEveryBackedUpFolder() async {
        let ssd = "/Volumes/Photos SSD"
        let cat = FakeCatalog(["Mac": tree + [f(ssd + "/trip/1.jpg")]])
        let m = model(cat, backups: [backup(sources: ["/Users/me", ssd])])
        m.search = "jpg"
        await m.waitForLoad()
        XCTAssertEqual(Set(cat.calls), ["Mac:/Users/me", "Mac:/Volumes/Photos SSD"])
        XCTAssertEqual(m.rows.map(\.name), ["1.jpg", "holiday.jpg"])
    }

    // MARK: Backups

    func testBackblazeAndUnregisteredBackupsAreNotOffered() {
        let m = model(FakeCatalog([:]), backups: [backup("bb", dest: "backblaze"), backup("Mac"),
                                                  BackupStatus(name: "half", registered: false)])
        XCTAssertEqual(m.backupNames, ["Mac"])
        let none = model(FakeCatalog([:]), backups: [backup("bb", dest: "backblaze")])
        XCTAssertTrue(none.backupNames.isEmpty)
        XCTAssertFalse(none.canRestore)
    }

    func testSwitchingBackupStartsOverInTheOtherOne() async {
        let cat = FakeCatalog(["Mac": tree, "Work": [f("/Users/me/work.txt")]])
        let backups = [backup("Mac"), backup("Work")]
        let m = model(cat, backups: backups)
        await m.waitForLoad()
        m.open("/Users/me/Documents")
        m.choose(backup: "Work", backups: backups)
        await m.waitForLoad()
        XCTAssertEqual(m.backup, "Work")
        XCTAssertEqual(m.folder, "/Users/me", "starts at the top of the other backup")
        XCTAssertEqual(m.rows.map(\.name), ["work.txt"])
        XCTAssertEqual(cat.calls.last, "Work:/Users/me")
    }

    func testReconfiguringWithTheSameBackupsKeepsYourPlace() async {
        let cat = FakeCatalog(["Mac": tree])
        let m = model(cat)
        await m.waitForLoad()
        m.open("/Users/me/Documents")
        m.configure(backups: [backup()])
        XCTAssertEqual(m.folder, "/Users/me/Documents", "the 5 s status refresh must not reset the window")
        XCTAssertEqual(cat.calls.count, 1)
    }

    // MARK: Errors

    func testALoadFailureShowsTheEnginesTextAndReloadRetries() async {
        let cat = FakeCatalog(["Mac": tree], failure: "error: the index is locked")
        let m = model(cat)
        await m.waitForLoad()
        XCTAssertEqual(m.loadError, "error: the index is locked")
        XCTAssertTrue(m.rows.isEmpty)
        cat.failure = nil
        m.reload()
        await m.waitForLoad()
        XCTAssertNil(m.loadError)
        XCTAssertFalse(m.rows.isEmpty)
    }

    // MARK: Versions and restore

    func testLatestVersionIsChosenByDefaultAndSelectingResetsIt() async {
        let file = f("/Users/me/a.txt", versions: [v(100), v(300), v(200)])
        XCTAssertEqual(file.versions.map(\.uploadedAt), [300, 200, 100], "newest first, whatever order the engine used")
        let m = model(FakeCatalog(["Mac": [file, f("/Users/me/b.txt")]]))
        await m.waitForLoad()
        m.selection = "/Users/me/a.txt"
        XCTAssertEqual(m.chosenVersion?.uploadedAt, 300)
        m.selectedVersion = 100
        XCTAssertEqual(m.chosenVersion?.uploadedAt, 100)
        m.selection = "/Users/me/b.txt"
        XCTAssertNil(m.selectedVersion, "another file starts at its latest")
        XCTAssertEqual(m.chosenVersion?.uploadedAt, 1_765_203_600)
    }

    func testRestoringTheLatestPassesNoVersionAndKeepsTheName() async throws {
        var asked: [(String, String, String, Double?)] = []
        let m = model(FakeCatalog(["Mac": tree]), restore: { b, p, d, ver in asked.append((b, p, d, ver)); return .init(text: "ok", isError: false) })
        await m.waitForLoad()
        m.selection = "/Users/me/readme.md"
        XCTAssertTrue(m.canRestore)
        await m.restoreSelected()
        let dest = tmp.appendingPathComponent("Restored from Glaze/readme.md").path
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(asked[0].0, "Mac"); XCTAssertEqual(asked[0].1, "/Users/me/readme.md"); XCTAssertEqual(asked[0].2, dest)
        XCTAssertNil(asked[0].3)
        XCTAssertTrue(FileManager.default.fileExists(atPath: tmp.appendingPathComponent("Restored from Glaze").path), "the folder is created")
        XCTAssertEqual(m.outcome, .init(text: "Restored “readme.md”", isError: false, restoredURL: URL(fileURLWithPath: dest)))
        XCTAssertFalse(m.isRestoring)
    }

    func testRestoringAnOlderVersionNamesItByDateAndPassesUploadedAt() async {
        var asked: [(String, Double?)] = []
        let file = f("/Users/me/Documents/report.pdf", versions: [v(1_765_203_600), v(1_764_770_520)])
        let m = model(FakeCatalog(["Mac": [file]]), restore: { _, _, d, ver in asked.append((d, ver)); return nil })
        await m.waitForLoad()
        m.open("/Users/me/Documents")
        m.selection = file.path
        m.selectedVersion = 1_764_770_520 // 2025-12-03 14:02 UTC
        await m.restoreSelected()
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(asked[0].0, tmp.appendingPathComponent("Restored from Glaze/report (2025-12-03 14.02).pdf").path)
        XCTAssertEqual(asked[0].1, 1_764_770_520)
    }

    func testRestoreNeverOverwritesAnExistingCopy() async throws {
        let dir = tmp.appendingPathComponent("Restored from Glaze")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "old".write(to: dir.appendingPathComponent("readme.md"), atomically: true, encoding: .utf8)
        try "old".write(to: dir.appendingPathComponent("readme 2.md"), atomically: true, encoding: .utf8)
        var dest = ""
        let m = model(FakeCatalog(["Mac": tree]), restore: { _, _, d, _ in dest = d; return nil })
        await m.waitForLoad()
        m.selection = "/Users/me/readme.md"
        await m.restoreSelected()
        XCTAssertEqual(dest, dir.appendingPathComponent("readme 3.md").path)
    }

    func testRestoreFailureShowsBzclientsOwnText() async {
        let m = model(FakeCatalog(["Mac": tree]), restore: { _, _, _, _ in .init(text: "error: server said no", isError: true) })
        await m.waitForLoad()
        m.selection = "/Users/me/readme.md"
        await m.restoreSelected()
        XCTAssertEqual(m.outcome, .init(text: "error: server said no", isError: true, restoredURL: nil))
    }

    func testAFileThatIsNotBackedUpYetCannotBeRestored() async {
        var called = false
        let m = model(FakeCatalog(["Mac": tree]), restore: { _, _, _, _ in called = true; return nil })
        await m.waitForLoad()
        m.selection = "/Users/me/new.txt"
        XCTAssertFalse(m.canRestore)
        await m.restoreSelected()
        XCTAssertFalse(called)
        m.selection = "/Users/me/Documents" // a folder: nothing to restore
        XCTAssertNil(m.selectedFile)
        XCTAssertFalse(m.canRestore)
    }

    func testChosenDestinationIsUsed() async {
        let other = tmp.appendingPathComponent("Elsewhere")
        var dest = ""
        let m = model(FakeCatalog(["Mac": tree]), restore: { _, _, d, _ in dest = d; return nil })
        m.destinationFolder = other
        await m.waitForLoad()
        m.selection = "/Users/me/readme.md"
        await m.restoreSelected()
        XCTAssertEqual(dest, other.appendingPathComponent("readme.md").path)
    }

    // MARK: Destination names

    func testDestinationNames() {
        let dir = URL(fileURLWithPath: "/d")
        let taken: Set<String> = ["/d/a.txt", "/d/a 2.txt", "/d/.bashrc", "/d/Makefile"]
        func t(_ n: String, older: Date? = nil) -> String {
            RestoreDestination.target(in: dir, fileName: n, olderVersion: older, timeZone: TimeZone(identifier: "UTC")!, exists: { taken.contains($0) }).path
        }
        XCTAssertEqual(t("b.txt"), "/d/b.txt")
        XCTAssertEqual(t("a.txt"), "/d/a 3.txt")
        XCTAssertEqual(t(".bashrc"), "/d/.bashrc 2")
        XCTAssertEqual(t("Makefile"), "/d/Makefile 2")
        XCTAssertEqual(t("a.tar.gz"), "/d/a.tar.gz")
        XCTAssertEqual(t("a.txt", older: Date(timeIntervalSince1970: 1_764_770_520)), "/d/a (2025-12-03 14.02).txt")
        XCTAssertEqual(RestoreDestination.defaultFolder(downloads: URL(fileURLWithPath: "/Users/me/Downloads")).path,
                       "/Users/me/Downloads/Restored from Glaze")
    }
}

/// The real catalog: `bzclient --profile N ls --under <dir> --json`, through a fake binary.
final class RunnerCatalogTests: XCTestCase {
    var dir: URL!
    var log: URL!
    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("glaze-cat-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        log = dir.appendingPathComponent("argv.log")
    }
    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: dir) }

    func catalog(_ script: String) throws -> RunnerRestoreCatalog {
        let bin = dir.appendingPathComponent("bzclient")
        try "#!/bin/sh\necho \"$*\" >> \"$FAKE_LOG\"\n\(script)\n".write(to: bin, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: bin.path)
        return RunnerRestoreCatalog(runner: BZClientRunner(binary: bin, environment: ["FAKE_LOG": log.path, "PATH": "/usr/bin:/bin"]))
    }

    func testAsksForTheBackupAndFolderAndDecodesTheListing() async throws {
        let json = #"{"v":1,"backup":"Mac","future":1,"files":[{"path":"/Users/me/a b.txt","size":123,"mtime":1765000000,"uploaded_at":1765203600,"exists_locally":false,"state":"uploaded","versions":[{"uploaded_at":1765203600,"size":123},{"uploaded_at":1765100000,"size":99}],"extra":true},{"path":"/Users/me/p.txt","state":"pending","versions":[]},{"path":"/Users/me/bare"}]}"#
        let c = try catalog("echo '\(json)'")
        let files = try await c.files(backup: "Mac", under: "/Users/me")
        XCTAssertEqual(try String(contentsOf: log).trimmingCharacters(in: .newlines), "--profile Mac ls --under /Users/me --json")
        XCTAssertEqual(files.count, 3)
        XCTAssertEqual(files[0].name, "a b.txt")
        XCTAssertTrue(files[0].isDeleted)
        XCTAssertEqual(files[0].versions.map(\.uploadedAt), [1765203600, 1765100000])
        XCTAssertEqual(files[0].versions.map(\.size), [123, 99])
        XCTAssertFalse(files[1].canRestore)
        XCTAssertEqual(files[1].state, "pending")
        XCTAssertFalse(files[2].isDeleted, "missing fields get defaults")
    }

    func testAnEmptyBackupIsAnEmptyList() async throws {
        let c = try catalog(#"echo '{"v":1,"backup":"x","files":[]}'"#)
        let files = try await c.files(backup: "x", under: "/h")
        XCTAssertTrue(files.isEmpty)
    }

    func testEngineErrorsAreShownAsTheEngineSaidThem() async throws {
        let c = try catalog(#"echo 'error: no such backup "x"' >&2; exit 1"#)
        do { _ = try await c.files(backup: "x", under: "/h"); XCTFail("should throw") }
        catch { XCTAssertEqual((error as? RestoreFailure)?.message, #"error: no such backup "x""#) }
    }

    func testUnreadableOutputIsAnError() async throws {
        let c = try catalog("echo 'not json'")
        do { _ = try await c.files(backup: "x", under: "/h"); XCTFail("should throw") }
        catch { XCTAssertEqual((error as? RestoreFailure)?.message, "Unexpected output from bzclient") }
    }
}
