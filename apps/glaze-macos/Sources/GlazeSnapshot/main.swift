import SwiftUI
import AppKit
import GlazeCore
import GlazeUI

// Renders the menu and setup window for fixture states to PNGs: `swift run GlazeSnapshot [outdir]`.
// ImageRenderer draws SwiftUI's glassEffect surfaces, but not AppKit-backed controls (buttons, text
// fields, checkboxes), so those are swapped for drawn look-alikes via `glazeSnapshotMode`.
// (Capturing a real window needs Screen Recording permission, which a build/CI shell lacks.)
// See docs/approach/macos-app.md.
Strings.displayLocale = Locale(identifier: "en_US") // reproducible images
Strings.displayTimeZone = TimeZone(identifier: "UTC")!
let now = Date(timeIntervalSince1970: 1_765_207_200)
func at(_ secondsAgo: Double) -> Double { now.timeIntervalSince1970 - secondsAgo }

func report(_ daemon: DaemonInfo, _ backups: [BackupStatus]) -> StatusReport {
    StatusReport(daemon: daemon, backups: backups)
}
let home = ["/Users/me"]

let unsavedKey = PendingRecoveryKey(key: "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567", backup: "Mum's MacBook", origin: .setup)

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
    ("backblaze-alongside", report(DaemonInfo(), [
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
]

typealias SetupFixture = (String, SetupCoordinator)
@MainActor func setupFixtures() -> [SetupFixture] {
    let key = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567"
    return [
        ("setup-destination", .fixture(step: .destination, serverURL: "https://backup.example.com")),
        ("setup-password", .fixture(step: .challenge("password"), answer: "hunter22",
                                    errorMessage: "That password didn't work. Please try again.")),
        ("setup-code", .fixture(step: .challenge("totp"), answer: "482")),
        ("setup-folders", .fixture(step: .folders, folders: ["/Users/me", "/Volumes/Photos/Family"])),
        // The key arrives at registration and is shown first, before the folders.
        ("setup-recovery-key-after-signin", .fixture(step: .recoveryKey, recoveryKey: key)),
        ("setup-recovery-key", .fixture(step: .recoveryKey, recoveryKey: key, recoveryConfirmed: true)),
        ("setup-finish-folders", .fixture(step: .folders, purpose: .finishSetup(backup: "Macbook"))),
        ("setup-edit-folders", .fixture(step: .folders, purpose: .editFolders(backup: "Macbook"),
                                        folders: ["/Users/me/Documents", "/Users/me/Pictures"])),
        ("setup-new-key-intro", .fixture(step: .newKeyIntro, purpose: .recoveryKey(backup: "Macbook"))),
        ("setup-new-key", .fixture(step: .recoveryKey, purpose: .recoveryKey(backup: "Macbook"), recoveryKey: key)),
        ("setup-done", .fixture(step: .done, folders: ["/Users/me"], recoveryKeySaved: true)),
        ("setup-done-backblaze", .fixture(step: .done, choice: .backblaze, folders: ["/Users/me"])),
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
    ]
}

let outDir = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? "snapshots")

/// A wallpaper stand-in so translucency is visible behind the menu panel.
struct Backdrop<Content: View>: View {
    let dark: Bool
    @ViewBuilder var content: Content
    var body: some View {
        content
            .padding(36)
            .background(LinearGradient(colors: dark ? [Color(red: 0.10, green: 0.12, blue: 0.25), Color(red: 0.35, green: 0.18, blue: 0.40)]
                                                    : [Color(red: 0.55, green: 0.75, blue: 0.95), Color(red: 0.95, green: 0.80, blue: 0.85)],
                                       startPoint: .topLeading, endPoint: .bottomTrailing))
    }
}

/// What the MenuBarExtra window draws around `MenuView`: a rounded glass (macOS 26+) or material panel.
struct PanelChrome<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 22, style: .continuous)
        if #available(macOS 26, *) {
            content.glassEffect(.regular, in: shape)
        } else {
            content.background(.regularMaterial, in: shape)
        }
    }
}

@MainActor func capture<V: View>(_ view: V, name: String, dark: Bool) {
    let r = ImageRenderer(content: view
        .environment(\.colorScheme, dark ? .dark : .light)
        .environment(\.glazeSnapshotMode, true))
    r.scale = 2
    let url = outDir.appendingPathComponent("\(name).png")
    guard let cg = r.cgImage,
          let data = NSBitmapImageRep(cgImage: cg).representation(using: .png, properties: [:]) else { print("failed: \(name)"); return }
    try? data.write(to: url)
    print("wrote \(url.path)")
}

/// The setup window as macOS 26 draws it: a rounded window with a title bar and traffic lights.
struct SetupWindowChrome<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 26, style: .continuous)
        VStack(spacing: 0) {
            ZStack {
                HStack(spacing: 8) {
                    ForEach([Color.red, .yellow, .green], id: \.self) { Circle().fill($0.opacity(0.85)).frame(width: 12, height: 12) }
                    Spacer()
                }
                Text("Set Up Glaze").font(.headline)
            }
            .padding(.horizontal, 18).frame(height: 44)
            content
        }
        .background(Color(nsColor: .windowBackgroundColor), in: shape)
        .clipShape(shape)
        .overlay(shape.strokeBorder(.primary.opacity(0.15)))
        .shadow(color: .black.opacity(0.25), radius: 18, y: 8)
    }
}

/// The restore window as macOS 26 draws it: title bar and toolbar (drawn look-alike) over the content.
struct RestoreWindowChrome: View {
    @ObservedObject var model: RestoreBrowserModel
    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 26, style: .continuous)
        VStack(spacing: 0) {
            RestoreToolbarLook(title: model.title, canGoUp: model.canGoUp,
                               backupName: model.backupNames.count > 1 ? model.backup : nil, search: model.search)
            Divider()
            RestoreBrowserView(model: model, backups: restoreBackups)
                .frame(width: 860, height: 520)
        }
        .background(Color(nsColor: .windowBackgroundColor), in: shape)
        .clipShape(shape)
        .overlay(shape.strokeBorder(.primary.opacity(0.15)))
        .shadow(color: .black.opacity(0.25), radius: 18, y: 8)
    }
}

@MainActor func renderAll() {
    try? FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
    for (name, rep, err) in fixtures {
        let store = StatusStore(report: rep, fetchError: err,
                                pendingRecoveryKey: name == "recovery-key-unsaved" ? unsavedKey : nil, now: { now })
        for dark in (name == "backed-up" ? [false, true] : [false]) {
            let view = Backdrop(dark: dark) { PanelChrome { MenuView(store: store, actions: .none) } }
            capture(view, name: name + (dark ? "-dark" : ""), dark: dark)
        }
    }
    for (name, model) in restoreFixtures() {
        capture(Backdrop(dark: false) { RestoreWindowChrome(model: model) }, name: name, dark: false)
    }
    for (name, coordinator) in setupFixtures() {
        for dark in (name == "setup-destination" ? [false, true] : [false]) {
            capture(Backdrop(dark: dark) { SetupWindowChrome { SetupView(setup: coordinator) } },
                    name: name + (dark ? "-dark" : ""), dark: dark)
        }
    }
}

/// The real NSAlert the setup window shows when closed before the key is confirmed, drawn by AppKit.
@MainActor func captureCloseAlert(dark: Bool) {
    let alert = RecoveryKeyPrompt.makeAlert()
    alert.window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
    alert.layout()
    guard let view = alert.window.contentView,
          let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { print("failed: alert"); return }
    view.cacheDisplay(in: view.bounds, to: rep)
    guard let data = rep.representation(using: .png, properties: [:]) else { return }
    let url = outDir.appendingPathComponent("setup-close-prompt\(dark ? "-dark" : "").png")
    try? data.write(to: url)
    print("wrote \(url.path)")
}

NSApplication.shared.setActivationPolicy(.accessory)
NSApplication.shared.finishLaunching()
// Glass is composited by the window server: ImageRenderer draws it as empty until the process has
// shown at least one window. Keep a tiny transparent one up for the whole run.
let primeWindow = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 10, height: 10), styleMask: [.borderless],
                           backing: .buffered, defer: false)
primeWindow.contentView = NSHostingView(rootView: Color.clear)
primeWindow.backgroundColor = .clear
primeWindow.orderFront(nil)
RunLoop.current.run(until: Date().addingTimeInterval(0.3))
MainActor.assumeIsolated { renderAll(); captureCloseAlert(dark: false) }
