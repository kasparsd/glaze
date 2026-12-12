import SwiftUI
import AppKit
import GlazeCore
import GlazeUI

// Renders Settings, the setup sheet and the restore window for fixture states to PNGs, and the menu to text:
//   swift run GlazeSnapshot [outdir]                    (default: snapshots)
//   GLAZE_SNAPSHOT_LEGACY=1 swift run GlazeSnapshot snapshots/legacy
// Every scenario is hosted in a real offscreen NSWindow (NSHostingView / NSHostingController) and captured
// with bitmapImageRepForCachingDisplay + cacheDisplay, so AppKit controls (buttons, text fields, Table,
// toolbar, search field, inspector) are the real ones. No drawn look-alikes.
// GLAZE_SNAPSHOT_LEGACY=1 sets `glazeLegacyStyle`: it flips the choices the views make themselves.
// It cannot make the OS draw its pre-26 controls: on a newer system the controls are still that system's.
// Known limitation: the windows are never really active (no focus, off screen), so AppKit draws every
// accent-filled control in its inactive look: the default button (`.borderedProminent` +
// `.keyboardShortcut(.defaultAction)`) is white like the others, radio buttons are black, and the title bar
// is grey. Tried and not enough: activating the app, a key window on screen, `\.controlActiveState = .key`.
// The views are right (one prominent default button per page); the real app draws the blue default button.
// Don't swap in drawn buttons to make the images look right (AGENTS.md, rule 5).
// Its windows stay off screen and it never takes focus. The tool must run outside a sandbox (in a sandbox the windows render empty). See docs/approach/macos-app.md.
Strings.displayLocale = Locale(identifier: "en_US") // reproducible images
Strings.displayTimeZone = TimeZone(identifier: "UTC")!
let now = Date(timeIntervalSince1970: 1_765_207_200)
func at(_ secondsAgo: Double) -> Double { now.timeIntervalSince1970 - secondsAgo }

func report(_ daemon: DaemonInfo, _ backups: [BackupStatus]) -> StatusReport {
    StatusReport(daemon: daemon, backups: backups)
}
let home = ["/Users/me"]

let unsavedKey = PendingRecoveryKey(key: "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567", backup: "Mum's MacBook", origin: .setup)

/// Three backups to three places, the photos duplicated off-site.
let several: [BackupStatus] = [
    BackupStatus(name: "Home-NAS", server: "https://nas.local", sources: home, files: 120345, uploaded: 120345,
                 lastBackupAt: at(300), label: "Home NAS", account: "anna@example.com"),
    BackupStatus(name: "Photos-offsite", server: "https://backup.dads-house.net",
                 sources: ["/Users/me/Pictures", "/Volumes/Photos SSD"], files: 41000, uploaded: 41000,
                 lastBackupAt: at(7200), label: "Photos offsite", account: "anna@example.com"),
    BackupStatus(name: "Work-documents", server: "production", destination: "backblaze", recovery: "unsupported",
                 sources: ["/Users/me/Documents"], files: 3200, uploaded: 3200, lastBackupAt: at(1500),
                 health: [HealthProblem(condition: "unverified", detail: "Backblaze destination: restore is unverified")],
                 label: "Work documents", account: "anna@work.example"),
]

let fixtures: [(String, StatusReport?, String?)] = [
    ("backed-up", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120345, lastBackupAt: at(300))]), nil),
    ("backing-up", report(DaemonInfo(state: "uploading"), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120300, pending: 45,
                     lastBackupAt: at(3 * 3600),
                     health: [HealthProblem(condition: "pending", detail: "45 files waiting")])]), nil),
    ("needs-attention", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120300, pending: 45,
                     lastBackupAt: at(2 * 86400 + 600),
                     health: [HealthProblem(condition: "full_disk_access",
                                            detail: "Glaze needs Full Disk Access to back up Mail and Photos"),
                              HealthProblem(condition: "pending", detail: "45 files waiting")])]), nil),
    ("backblaze-upload", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", destination: "backblaze", recovery: "unsupported",
                     sources: home, files: 98000, uploaded: 98000, lastBackupAt: at(1500),
                     health: [HealthProblem(condition: "unverified", detail: "Backblaze destination: restore is unverified")])]), nil),
    ("full-disk-access", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 90000, pending: 30345,
                     lastBackupAt: at(3600),
                     health: [HealthProblem(condition: "full_disk_access", detail: "macOS is blocking access to Mail and Photos", reportedKind: "problem"),
                              HealthProblem(condition: "pending", detail: "30,345 files waiting", reportedKind: "progress")])]), nil),
    // Registered, but setup stopped before the folders step: nothing is being backed up.
    ("finish-setup", report(DaemonInfo(running: false, state: "stopped"), [
        BackupStatus(name: "Mum's MacBook", sources: [], lastBackupAt: nil)]), nil),
    // A Glaze server backup and a Backblaze upload side by side: never green.
    ("mixed-destinations", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120345, lastBackupAt: at(300)),
        BackupStatus(name: "Backblaze", destination: "backblaze", recovery: "unsupported", sources: home,
                     files: 98000, uploaded: 98000, lastBackupAt: at(1500),
                     health: [HealthProblem(condition: "unverified", detail: "Backblaze destination: restore is unverified")])]), nil),
    ("first-backup", report(DaemonInfo(state: "uploading"), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 75000, pending: 45345,
                     lastBackupAt: nil,
                     health: [HealthProblem(condition: "pending", detail: "first backup in progress: 45,345 files waiting", reportedKind: "progress")])]), nil),
    ("moved", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120345, lastBackupAt: at(86400 * 9),
                     health: [HealthProblem(condition: "moved", detail: "registered by host ABC123")])]), nil),
    // A drive that is unplugged: calm, still green.
    ("drive-absent", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", sources: home + ["/Volumes/Photos SSD"], files: 120345, uploaded: 120345,
                     lastBackupAt: at(86400), lastCompletePassAt: at(600),
                     absentSources: [AbsentSource(path: "/Volumes/Photos SSD", label: "Photos SSD", since: at(3 * 86400))],
                     health: [HealthProblem(condition: "drive_absent", detail: "Photos SSD not connected for 3d0h", reportedKind: "info")])]), nil),
    ("recovery-key-unsaved", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120345, lastBackupAt: at(300))]), nil),
    ("update-glaze", StatusReport(v: 2, daemon: DaemonInfo(), backups: [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120345, lastBackupAt: at(300))]), nil),
    ("daemon-stopped", report(DaemonInfo(running: false, state: "stopped"), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120345, lastBackupAt: at(5 * 3600))]), nil),
    ("not-set-up", nil, nil),
    ("several-backups", report(DaemonInfo(), several), nil),
]

/// What `access --json` says, with `granted` readable and the rest refused.
func accessReport(granted: Set<String>) -> FullDiskAccess.Report {
    let places = [("mail", "Mail", "Library/Mail"), ("messages", "Messages", "Library/Messages"),
                  ("safari", "Safari", "Library/Safari/Bookmarks.plist"),
                  ("photos", "Photos library", "Pictures/Photos Library.photoslibrary")]
        .map { FullDiskAccess.Place(id: $0.0, name: $0.1, path: "/Users/me/\($0.2)", readable: granted.contains($0.0)) }
    return FullDiskAccess.Report(fullDiskAccess: granted.count == places.count, places: places)
}

typealias SetupFixture = (String, SetupCoordinator)
@MainActor func setupFixtures() -> [SetupFixture] {
    let key = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567"
    let found = Takeover.Findings(inLog: 120_345, unchanged: 120_102, unchangedBytes: 412_000_000_000,
                                  changed: 243, changedBytes: 1_300_000_000)
    return [
        ("setup-welcome", .fixture(step: .welcome)),
        ("setup-welcome-backblaze-app", .fixture(step: .welcome, hasBackblazeApp: true)),
        ("setup-takeover", .fixture(step: .takeover, hasBackblazeApp: true)),
        ("setup-takeover-found", .fixture(step: .takeover, hasBackblazeApp: true, takeoverFindings: found)),
        ("setup-takeover-running", .fixture(step: .takeover, hasBackblazeApp: true, takeoverFindings: found,
                                            takeoverProblem: .init(Strings.takeoverStillRunning))),
        ("setup-takeover-no-access", .fixture(step: .takeover, hasBackblazeApp: true,
                                              takeoverProblem: .init(Strings.takeoverNoAccess, needsFullDiskAccess: true))),
        ("setup-takeover-folders", .fixture(step: .folders, choice: .backblaze, tookOver: true)),
        ("setup-access-takeover", .fixture(step: .fullDiskAccess, choice: .backblaze, hasBackblazeApp: true,
                                           access: accessReport(granted: []), afterAccess: .takeoverCheck)),
        ("setup-access-waiting", .fixture(step: .fullDiskAccess, choice: .backblaze, access: accessReport(granted: []),
                                          afterAccess: .finishing, openedPrivacySettings: true)),
        ("setup-access-27-3", .fixture(step: .fullDiskAccess, choice: .backblaze, hasBackblazeApp: true,
                                       access: accessReport(granted: []), afterAccess: .takeoverCheck, accessFlow: .chooseOrBypass)),
        ("setup-access-partial", .fixture(step: .fullDiskAccess, choice: .backblaze, access: accessReport(granted: ["photos"]),
                                          afterAccess: .finishing, accessFlow: .chooseOrBypass, openedPrivacySettings: true)),
        ("setup-access-granted", .fixture(step: .fullDiskAccess, choice: .backblaze,
                                          access: accessReport(granted: ["mail", "messages", "safari", "photos"]),
                                          afterAccess: .finishing, openedPrivacySettings: true, restartedService: true)),
        ("setup-access-again", .fixture(step: .fullDiskAccess, purpose: .fullDiskAccess, access: accessReport(granted: []))),
        ("setup-signin", .fixture(step: .signIn, choice: .backblaze, email: "mum@example.com", password: "hunter22")),
        ("setup-signin-server", .fixture(step: .signIn, serverURL: "https://backup.example.com")),
        ("setup-password-error", .fixture(step: .signIn, choice: .backblaze, email: "mum@example.com",
                                          errorMessage: "That password didn't work. Please try again.")),
        ("setup-code", .fixture(step: .code("totp"), serverURL: "https://backup.example.com", email: "mum@example.com",
                                password: "hunter22", answer: "482")),
        ("setup-code-sms-error", .fixture(step: .code("sms"), choice: .backblaze, email: "mum@example.com", password: "hunter22",
                                          errorMessage: Strings.badTextedCode)),
        ("setup-folders", .fixture(step: .folders, folders: ["/Users/me", "/Volumes/Photos/Family"])),
        // The key arrives at registration and is shown first, before the folders.
        ("setup-recovery-key-after-signin", .fixture(step: .recoveryKey, recoveryKey: key)),
        ("setup-recovery-key", .fixture(step: .recoveryKey, recoveryKey: key, recoveryConfirmed: true)),
        ("setup-finish-folders", .fixture(step: .folders, purpose: .finishSetup(backup: "Macbook"))),
        ("setup-new-key-intro", .fixture(step: .newKeyIntro, purpose: .recoveryKey(backup: "Macbook"))),
        ("setup-new-key", .fixture(step: .recoveryKey, purpose: .recoveryKey(backup: "Macbook"), recoveryKey: key)),
        ("setup-finishing", .fixture(step: .finishing)),
        ("setup-add-signin", .fixture(step: .signIn, purpose: .addBackup, serverURL: "https://offsite.example.com",
                                      displayName: "Photos offsite", existingBackups: [several[0]])),
        ("setup-add-folders", .fixture(step: .folders, purpose: .addBackup, folders: ["/Users/me/Pictures"],
                                       displayName: "Photos offsite", existingBackups: [several[0]])),
    ]
}


// MARK: Restore window fixtures

let restoreBackups = [BackupStatus(name: "Mum's MacBook", sources: home),
                      BackupStatus(name: "Work Mac", sources: ["/Users/me/Work"])]
func rfile(_ name: String, deleted: Bool = false, size: Int64 = 48_000, daysOld: Double = 30,
           versions: [Double] = [3600]) -> RestorableFile {
    RestorableFile(path: "/Users/me/Documents/" + name, size: size, mtime: at(86400 * daysOld), existsLocally: !deleted,
                   versions: versions.map { RestoreVersion(uploadedAt: at($0), size: size) })
}
let restoreFiles: [RestorableFile] = [
    RestorableFile(path: "/Users/me/Documents/Taxes/2025 return.pdf", size: 1_200_000, mtime: at(86400 * 200), versions: [RestoreVersion(uploadedAt: at(86400 * 3), size: 1_200_000)]),
    RestorableFile(path: "/Users/me/Documents/Taxes/2024 return.pdf", size: 1_100_000, mtime: at(86400 * 560), existsLocally: false, versions: [RestoreVersion(uploadedAt: at(86400 * 400), size: 1_100_000)]),
    RestorableFile(path: "/Users/me/Documents/Letters/Dear Anna.pages", size: 220_000, mtime: at(86400 * 90), versions: [RestoreVersion(uploadedAt: at(86400 * 80), size: 220_000)]),
    rfile("Budget 2026.xlsx", size: 84_000, daysOld: 2, versions: [7200, 86400 * 2, 86400 * 9]),
    rfile("Cover letter.pdf", deleted: true, size: 132_000, daysOld: 12, versions: [86400 * 12, 86400 * 20, 86400 * 41]),
    rfile("Holiday plans.pages", size: 3_400_000, daysOld: 60, versions: [86400 * 59]),
    rfile("Recipe ideas.txt", size: 2_300, daysOld: 400, versions: [86400 * 399]),
    RestorableFile(path: "/Users/me/Documents/Notes for later.txt", size: 100, mtime: at(60), state: "pending", versions: []),
]
@MainActor func restoreFixtures() -> [(String, RestoreBrowserModel)] {
    let dest = RestoreDestination.defaultFolder(downloads: URL(fileURLWithPath: "/Users/me/Downloads"), home: URL(fileURLWithPath: "/Users/me"))
    func model(search: String = "", selection: String? = nil, version: Double? = nil, outcome: RestoreBrowserModel.Outcome? = nil,
               backups: [BackupStatus] = [restoreBackups[0]]) -> RestoreBrowserModel {
        .fixture(backups: backups, folder: "/Users/me/Documents", files: restoreFiles, search: search, selection: selection,
                 selectedVersion: version, destination: dest, outcome: outcome)
    }
    let cover = "/Users/me/Documents/Cover letter.pdf"
    return [
        ("restore-browser", model(backups: restoreBackups)),
        ("restore-versions", model(selection: cover, version: at(86400 * 20))),
        ("restore-restored", model(selection: "/Users/me/Documents/Budget 2026.xlsx",
                                   outcome: .init(text: "Restored “Budget 2026.xlsx”", isError: false,
                                                  restoredURL: dest.appendingPathComponent("Budget 2026.xlsx")))),
        ("restore-search", model(search: "return")),
        ("restore-sidebar", .fixture(backups: [BackupStatus(name: "Mum's MacBook", sources: home + ["/Volumes/Photos"])],
                                      folder: nil, files: restoreFiles, destination: dest)),
        ("restore-empty", .fixture(backups: [restoreBackups[0]], folder: "/Users/me/Empty", files: [], destination: dest)),
    ]
}

let legacy = ProcessInfo.processInfo.environment["GLAZE_SNAPSHOT_LEGACY"] == "1"
let outDir = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? (legacy ? "snapshots/legacy" : "snapshots"))

@MainActor func write(_ rep: NSBitmapImageRep?, name: String) {
    guard let rep, let data = rep.representation(using: .png, properties: [:]) else { print("failed: \(name)"); return }
    let url = outDir.appendingPathComponent("\(name).png")
    try? data.write(to: url)
    print("wrote \(url.path)")
}

@MainActor func snapshot(of view: NSView) -> NSBitmapImageRep? {
    view.layoutSubtreeIfNeeded()
    guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return nil }
    view.cacheDisplay(in: view.bounds, to: rep)
    return rep
}

/// Never on screen and never takes focus, so rendering doesn't interrupt other work. It reports
/// itself as key so that controls draw as they do in the front window.
final class OffscreenWindow: NSWindow {
    override var isKeyWindow: Bool { true }
    override var isMainWindow: Bool { true }
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }

    func showOffscreen() {
        setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        orderFrontRegardless()
    }
}

func spin(_ seconds: Double = 0.5) { RunLoop.current.run(until: Date().addingTimeInterval(seconds)) }

@MainActor func appearance(dark: Bool) -> NSAppearance? { NSAppearance(named: dark ? .darkAqua : .aqua) }

/// The menu bar extra is a system menu, which can't be drawn without opening it on screen (and taking
/// focus). So it is written as text instead: the items AppKit builds from the view, in order.
/// "(dimmed)" is a disabled item, "✓" a checked one, "[name]" an item's symbol is not recorded.
@MainActor func writeMenu(_ view: MenuView, name: String) {
    guard #available(macOS 14.4, *) else { print("skipped (needs macOS 14.4): \(name)"); return }
    let menu = NSHostingMenu(rootView: view)
    menu.update()
    spin(0.2)
    var lines: [String] = []
    for item in menu.items {
        if item.isSeparatorItem { lines.append("----"); continue }
        var line = (item.state == .on ? "✓ " : "  ") + item.title
        if !item.keyEquivalent.isEmpty { line += "  ⌘" + item.keyEquivalent.uppercased() }
        if !item.isEnabled { line += "  (dimmed)" }
        lines.append(line)
    }
    let url = outDir.appendingPathComponent("\(name).txt")
    try? (lines.joined(separator: "\n") + "\n").write(to: url, atomically: true, encoding: .utf8)
    print("wrote \(url.path)")
}

/// A titled window with a real title bar and toolbar (SwiftUI toolbar items bridge to NSToolbar through the hosting controller).
@MainActor func captureWindow<V: View>(_ view: V, title: String, size: NSSize?, name: String, dark: Bool, resizable: Bool = true) {
    let controller = NSHostingController(rootView: view.environment(\.glazeLegacyStyle, legacy))
    if #available(macOS 14, *) { controller.sceneBridgingOptions = .all }
    var mask: NSWindow.StyleMask = [.titled, .closable, .miniaturizable]
    if resizable { mask.insert(.resizable) }
    // Settings has a sidebar that reaches the top of its window, as the app's `Window` scene draws it.
    let hasSidebar = view is SettingsView
    if hasSidebar { mask.insert(.fullSizeContentView) }
    let fitted = size ?? controller.view.fittingSize
    let w = OffscreenWindow(contentRect: NSRect(origin: .zero, size: fitted), styleMask: mask, backing: .buffered, defer: false)
    w.contentViewController = controller
    if hasSidebar { w.toolbarStyle = .unified }
    w.setContentSize(fitted)
    w.title = title
    w.appearance = appearance(dark: dark)
    w.showOffscreen()
    spin(1.0)
    if size == nil { w.setContentSize(controller.view.fittingSize); spin(0.3) }
    if let frame = w.contentView?.superview { write(snapshot(of: frame), name: name) }
    w.orderOut(nil)
}

/// The changelog the fixtures ship (the real one is CHANGELOG.md at the repository root).
let fixtureChangelog = Changelog.parse("""
## 0.2.0 — 2026-12-20
Glaze now updates itself, and shows you what changed before you install.

- Backups switch to the new version on their own, after finishing what they're doing.
- **Fixed:** the menu no longer shows an old upload time after waking from sleep.

## 0.1.0 — 2026-12-12
The first test release of Glaze for Mac.

- Take over from the Backblaze app: Glaze carries on uploading the same folders to the same account.
- Restore Files… browses everything Glaze uploaded, including earlier versions.
- The menu bar shows at a glance whether your files are safe.
""")
let offerNotes = """
Glaze now updates itself, and shows you what changed before you install.

- Backups switch to the new version on their own, after finishing what they're doing.
- **Fixed:** the menu no longer shows an old upload time after waking from sleep.
"""
let offer = UpdateOffer(version: "0.2.0", build: "420", notes: offerNotes,
                        date: Date(timeIntervalSince1970: 1_797_724_800)) // 2026-12-20
/// An update marked critical in the feed.
let importantOffer = UpdateOffer(version: "0.2.1", build: "425", notes: """
Fixes a problem that could stop uploads to Backblaze after the computer woke from sleep.

- **Important:** install this soon if Glaze uploads to Backblaze.
""", isCritical: true, date: Date(timeIntervalSince1970: 1_797_811_200))
/// A long release: the pane shows its first blocks and More….
let longOffer = UpdateOffer(version: "0.3.0", build: "460", notes: """
Restores are faster, and your own server can now keep more versions.

- Restore Files… opens large backups in a moment instead of a minute.
- Choose how long your own server keeps deleted files.
- **Fixed:** a drive that was unplugged mid-upload no longer shows as missing.

### For your own server
- Recovery keys can be printed from Settings.
- The server checks its storage once a week and tells you if something is wrong.
""", date: Date(timeIntervalSince1970: 1_800_000_000))

/// A release build's updater (docs/approach/app-updates.md) at a given phase.
@MainActor func updater(_ phase: UpdatePhase = .idle, version: String = "0.1.0", updatedFrom: String? = nil) -> UpdateController {
    UpdateController(backend: FixtureUpdaterBackend(phase: phase, lastCheck: now.addingTimeInterval(-3 * 3600)),
                     currentVersion: version, changelog: fixtureChangelog, updatedFrom: updatedFrom)
}

let familyPayload = LicensePayload(kid: "2026a", lid: "01JF0000000000000000000000", plan: "family", products: ["backups"],
                                   seats: 6, to: "The Bērziņš family", email: "jane@example.com", iat: 1_765_500_000, pt: "2027-12-20")
let otherAppPayload = LicensePayload(kid: "2026a", lid: "01JF0000000000000000000001", plan: "passwords", products: ["passwords"],
                                     seats: 1, to: "The Bērziņš family", email: "jane@example.com", iat: 1_765_500_000, pt: "2027-12-20")
/// A token with only the required fields: no plan, name, seats or issue time.
let minimalPayload = LicensePayload(kid: "2026a", lid: "01JF0000000000000000000002", products: ["*"], pt: "2027-12-20")
let fixtureToken = "PSS14ZnWQjH7bUqvRkM9e2xTcPd8LsYfNa3GhVyDz5CtXoBw6EiKrAu1SmJ"

/// Every menu bar icon badge, as the system tints a template image: dark on a light bar, light on
/// a dark one. 18 pt glyphs on a 3x canvas, so the detail can be checked.
@MainActor func writeMenuBarIcons() {
    let badges = MenuBarIcon.Badge.allCases
    let cell: CGFloat = 30, scale: CGFloat = 3
    let size = NSSize(width: cell * CGFloat(badges.count), height: cell * 2)
    guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale), pixelsHigh: Int(size.height * scale),
                                     bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                     colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return }
    rep.size = size
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    for (row, (bar, ink)) in [(NSColor(white: 0.93, alpha: 1), NSColor.black), (NSColor(white: 0.12, alpha: 1), NSColor.white)].enumerated() {
        bar.setFill(); NSRect(x: 0, y: CGFloat(row) * cell, width: size.width, height: cell).fill()
        for (i, badge) in badges.enumerated() {
            let glyph = MenuBarIcon.image(badge: badge)
            let tinted = NSImage(size: glyph.size, flipped: false) { r in
                glyph.draw(in: r); ink.set(); r.fill(using: .sourceIn); return true
            }
            tinted.draw(in: NSRect(x: CGFloat(i) * cell + 6, y: CGFloat(row) * cell + 6, width: 18, height: 18))
        }
    }
    NSGraphicsContext.restoreGraphicsState()
    if let data = rep.representation(using: .png, properties: [:]) {
        let url = outDir.appendingPathComponent("menubar-icons.png")
        try? data.write(to: url); print("wrote \(url.path)")
    }
}

@MainActor func renderAll() {
    try? FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
    writeMenuBarIcons()
    for (name, rep, err) in fixtures {
        let store = StatusStore(report: rep, fetchError: err,
                                pendingRecoveryKey: name == "recovery-key-unsaved" ? unsavedKey : nil, now: { now })
        writeMenu(MenuView(store: store, actions: .none, updates: updater()), name: "menu-" + name)
    }
    if let backedUp = fixtures.first(where: { $0.0 == "backed-up" }) {
        for (name, u) in [("menu-update-available", updater(.available(offer))),
                          ("menu-update-ready", updater(.readyToInstall(offer))),
                          ("menu-updated", updater(version: "0.2.0", updatedFrom: "0.1.0"))] {
            writeMenu(MenuView(store: StatusStore(report: backedUp.1, now: { now }), actions: .none, updates: u), name: name)
        }
    }
    for (name, selected, backups, pending) in [("settings-backups", "Home-NAS", several, false),
                                               ("settings-photos", "Photos-offsite", several, false),
                                               ("settings-backblaze", "Work-documents", several, false),
                                               ("settings-unsaved-key", "Home-NAS", several, true),
                                               ("settings-empty", "", [], false)] {
        for dark in (name == "settings-backups" ? [false, true] : [false]) {
            let store = StatusStore(report: report(DaemonInfo(), backups),
                                    pendingRecoveryKey: pending ? unsavedKey : nil, now: { now })
            store.selectedBackup = selected
            captureWindow(SettingsView(store: store),
                          title: "Glaze Settings", size: NSSize(width: 760, height: 520),
                          name: name + (dark ? "-dark" : ""), dark: dark, resizable: false)
        }
    }
    // The whole Backups page, folders list and its + / − bar included (the window scrolls it at 500 pt).
    for (name, selected) in [("settings-backups-folders", "Photos-offsite"), ("settings-backups-folders-backblaze", "Work-documents")] {
        let store = StatusStore(report: report(DaemonInfo(), several), now: { now })
        store.selectedBackup = selected
        captureWindow(SettingsView(store: store, height: 900), title: "Glaze Settings",
                      size: NSSize(width: 760, height: 900), name: name, dark: false, resizable: false)
    }
    // Full Disk Access as its own notice with the button that fixes it, light and dark.
    if let access = fixtures.first(where: { $0.0 == "full-disk-access" }) {
        for dark in [false, true] {
            let store = StatusStore(report: access.1, fetchError: access.2, now: { now })
            captureWindow(SettingsView(store: store, height: 620), title: "Glaze Settings",
                          size: NSSize(width: 760, height: 620), name: "settings-backups-access" + (dark ? "-dark" : ""),
                          dark: dark, resizable: false)
        }
    }
    let updateStates: [(String, UpdateController, String, Bool)] = [
        ("settings-updates", updater(), "0.1.0 (412)", false),
        ("settings-updates-dark", updater(.available(offer)), "0.1.0 (412)", true),
        ("settings-updates-available", updater(.available(offer)), "0.1.0 (412)", false),
        ("settings-updates-downloading", updater(.downloading(offer, progress: 0.4)), "0.1.0 (412)", false),
        ("settings-updates-ready", updater(.readyToInstall(offer)), "0.1.0 (412)", false),
        ("settings-updates-up-to-date", updater(.upToDate(checkedAt: now)), "0.1.0 (412)", false),
        ("settings-updates-after-update", updater(version: "0.2.0", updatedFrom: "0.1.0"), "0.2.0 (420)", false),
        ("settings-updates-after-update-dark", updater(version: "0.2.0", updatedFrom: "0.1.0"), "0.2.0 (420)", true),
        ("settings-updates-unavailable", UpdateController.unavailable(), "0.1.0 (412)", false),
        ("settings-updates-long-notes", updater(.available(longOffer)), "0.2.0 (420)", false),
        ("settings-updates-important", updater(.available(importantOffer)), "0.1.0 (412)", false),
        ("settings-updates-failed", updater(.failed("The update server couldn’t be reached.")), "0.1.0 (412)", false),
    ]
    for dark in [false, true] {
        captureWindow(AllReleaseNotes(changelog: fixtureChangelog), title: "", size: nil,
                      name: dark ? "settings-updates-release-notes-dark" : "settings-updates-release-notes",
                      dark: dark, resizable: false)
    }
    for (name, updates, version, dark) in updateStates {
        let store = StatusStore(report: report(DaemonInfo(), several), now: { now })
        captureWindow(SettingsView(store: store, updates: updates, version: version, showsUpdates: true),
                      title: "Glaze Settings", size: NSSize(width: 760, height: 520), name: name, dark: dark, resizable: false)
    }
    let licenseStates: [(String, LicenseController, Bool, LicenseDraft?)] = [
        ("settings-license-unregistered", .fixture(.unregistered), false, nil),
        ("settings-license-supporter", .fixture(.supporter(familyPayload), token: fixtureToken), false, nil),
        ("settings-license-ended", .fixture(.ended(familyPayload), token: fixtureToken), false, nil),
        ("settings-license-other-app", .fixture(.otherApp(otherAppPayload), token: fixtureToken), false, nil),
        ("settings-license-not-valid", .fixture(.notValid(.badSignature), token: fixtureToken), false, nil),
        ("settings-license-entry-error", .fixture(.unregistered), false,
         LicenseDraft(text: "PSS14ZnWQjH7bUqvRkM9e2xTcPd8LsYfNa3GhVyDz", error: Strings.licenseEntryError(.invalid(.badSignature)))),
        // A link while another valid license is stored: the field is filled and asks before replacing.
        ("settings-license-from-link", .fixture(.supporter(familyPayload), token: fixtureToken), false,
         LicenseDraft(text: fixtureToken, note: Strings.licenseLinkReplaceNote)),
        ("settings-license-from-link-dark", .fixture(.supporter(familyPayload), token: fixtureToken), true,
         LicenseDraft(text: fixtureToken, note: Strings.licenseLinkReplaceNote)),
        // A link with nothing stored: added at once, and the pane says so.
        ("settings-license-link-added", .fixture(.supporter(familyPayload), token: fixtureToken, result: Strings.licenseAddedFromLink), false, nil),
        ("settings-license-link-added-dark", .fixture(.supporter(familyPayload), token: fixtureToken, result: Strings.licenseAddedFromLink), true, nil),
        // Check License: nothing newer, and a renewal.
        ("settings-license-check-up-to-date", .fixture(.supporter(familyPayload), token: fixtureToken, result: Strings.licenseUpToDate(familyPayload.pt)), false, nil),
        ("settings-license-check-up-to-date-dark", .fixture(.supporter(familyPayload), token: fixtureToken, result: Strings.licenseUpToDate(familyPayload.pt)), true, nil),
        ("settings-license-check-renewed", .fixture(.supporter(familyPayload), token: fixtureToken, result: Strings.licenseRenewed(familyPayload.pt)), false, nil),
        // Use a Different License… pressed.
        ("settings-license-replace", .fixture(.supporter(familyPayload), token: fixtureToken), false, LicenseDraft(replacing: true)),
        ("settings-license-replace-dark", .fixture(.supporter(familyPayload), token: fixtureToken), true, LicenseDraft(replacing: true)),
        // A token with only the required fields.
        ("settings-license-supporter-minimal", .fixture(.supporter(minimalPayload), token: fixtureToken), false, nil),
        ("settings-license-unregistered-dark", .fixture(.unregistered), true, nil),
        ("settings-license-supporter-dark", .fixture(.supporter(familyPayload), token: fixtureToken), true, nil),
    ]
    for (name, license, dark, draft) in licenseStates {
        let store = StatusStore(report: report(DaemonInfo(), several), now: { now })
        captureWindow(SettingsView(store: store, license: license, showsLicense: true, licenseDraft: draft),
                      title: "Glaze Settings", size: NSSize(width: 760, height: 520), name: name, dark: dark, resizable: false)
    }
    if let backedUp = fixtures.first(where: { $0.0 == "backed-up" }) {
        writeMenu(MenuView(store: StatusStore(report: backedUp.1, now: { now }), actions: .none, updates: updater(),
                           license: .fixture(.unregistered)), name: "menu-unregistered")
    }
    for (name, model) in restoreFixtures() {
        captureWindow(RestoreBrowserView(model: model, backups: restoreBackups), title: model.title,
                      size: NSSize(width: 1040, height: 600), name: name, dark: false)
    }
    for (name, coordinator) in setupFixtures() {
        for dark in (["setup-signin", "setup-welcome-backblaze-app"].contains(name) || name.hasPrefix("setup-access") ? [false, true] : [false]) {
            captureWindow(SetupView(setup: coordinator), title: "Set Up Glaze", size: nil,
                          name: name + (dark ? "-dark" : ""), dark: dark, resizable: false)
        }
    }
}

NSApplication.shared.setActivationPolicy(.accessory) // no Dock icon, never frontmost
NSApplication.shared.finishLaunching()
// The renderer isn't an app bundle, so give it the icon Glaze.app would have.
let iconFile = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
    .appendingPathComponent("../../../mocks/public/icons/caramel/Default-512.webp").standardized
guard let tile = NSImage(contentsOf: iconFile) else { fatalError("missing app icon at \(iconFile.path)") }
// The rendered tile fills its square; a macOS app icon leaves a margin (an 824 pt tile on a 1024 pt canvas).
NSApplication.shared.applicationIconImage = NSImage(size: NSSize(width: 1024, height: 1024), flipped: false) { canvas in
    tile.draw(in: canvas.insetBy(dx: 100, dy: 100))
    return true
}
MainActor.assumeIsolated { renderAll() }
