import XCTest
@testable import GlazeCore

final class ChangelogTests: XCTestCase {
    let file = """
    # Changelog

    What changed in Glaze, newest first.

    ## Unreleased
    - **New:** not shipped yet

    ## 0.10.0 — 2026-12-20
    Updates now live in Settings.

    - **New:** Settings › Updates shows what changed
      before you install.
    - **Fixed:** a crash when a drive was unplugged.

    ## 0.9.1 - 2026-12-01
    * **Fixed:** the menu showed the wrong time.

    ## [0.9.0] (2026-11-20)
    - First release.

    ## 0.8.0 — 2026-11-01
    A preview for testers.

    ### Your own server
    - Recovery keys.
    Works offline too.
    """

    func testParsesReleasesNewestFirstAndSkipsUnreleased() {
        let c = Changelog.parse(file)
        XCTAssertEqual(c.releases.map(\.version), ["0.10.0", "0.9.1", "0.9.0", "0.8.0"])
        XCTAssertEqual(c.releases.map(\.date), ["2026-12-20", "2026-12-01", "2026-11-20", "2026-11-01"])
        XCTAssertEqual(c.release("0.10.0")?.blocks, [
            .paragraph("Updates now live in Settings."),
            .bullet("**New:** Settings › Updates shows what changed before you install."),
            .bullet("**Fixed:** a crash when a drive was unplugged."),
        ])
        XCTAssertEqual(c.release("0.9.1")?.bullets, ["**Fixed:** the menu showed the wrong time."])
    }

    func testKeepsParagraphsBulletsAndSubheadingsInOrder() {
        XCTAssertEqual(Changelog.parse(file).release("0.8.0")?.blocks, [
            .paragraph("A preview for testers."),
            .heading("Your own server"),
            .bullet("Recovery keys. Works offline too."),
        ])
    }

    func testFeedNotesWithoutAHeadingBecomeOneRelease() {
        let c = Changelog.parse("- **New:** one\n- **Fixed:** two\n", version: "0.2.0")
        XCTAssertEqual(c.releases, [Changelog.Release(version: "0.2.0", blocks: [.bullet("**New:** one"), .bullet("**Fixed:** two")])])
    }

    func testWhatChangedSinceAnEarlierVersion() {
        let c = Changelog.parse(file)
        XCTAssertEqual(c.releases(after: "0.9.0", through: "0.10.0").map(\.version), ["0.10.0", "0.9.1"])
        XCTAssertEqual(c.releases(after: "0.9.1", through: "0.9.1").map(\.version), [])
        XCTAssertEqual(Changelog.compare("0.10.0", "0.9.1"), .orderedDescending)
        XCTAssertEqual(Changelog.compare("1.0", "1.0.0"), .orderedSame)
    }

    func testTheRepositoryChangelogParses() throws {
        let url = URL(fileURLWithPath: #filePath).appendingPathComponent("../../../../../CHANGELOG.md").standardized
        let c = Changelog.parse(try String(contentsOf: url, encoding: .utf8))
        XCTAssertFalse(c.releases.isEmpty)
        XCTAssertTrue(c.releases.allSatisfy { !$0.isEmpty }, "every release says what changed")
        XCTAssertEqual(c.releases.map(\.version), c.releases.map(\.version).sorted { Changelog.compare($0, $1) == .orderedDescending })
    }
}
