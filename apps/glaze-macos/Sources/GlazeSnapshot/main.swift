import SwiftUI
import AppKit
import GlazeCore
import GlazeUI

// Renders the menu for fixture states to PNGs: `swift run GlazeSnapshot [outdir]`.
Strings.displayLocale = Locale(identifier: "en_US") // reproducible images
let now = Date(timeIntervalSince1970: 1_765_207_200)
func at(_ secondsAgo: Double) -> Double { now.timeIntervalSince1970 - secondsAgo }

func report(_ daemon: DaemonInfo, _ backups: [BackupStatus]) -> StatusReport {
    StatusReport(daemon: daemon, backups: backups)
}
let home = ["/Users/me"]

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
                     health: [HealthProblem(condition: "unreadable", detail: "1,204 files can't be read (Operation not permitted)"),
                              HealthProblem(condition: "pending", detail: "30,345 files waiting")])]), nil),
    ("daemon-stopped", report(DaemonInfo(running: false, state: "stopped"), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 120345, lastBackupAt: at(5 * 3600))]), nil),
    ("not-set-up", nil, nil),
]

@MainActor func render() {
    let outDir = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? "snapshots")
    try? FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
    for (name, rep, err) in fixtures {
        let store = StatusStore(report: rep, fetchError: err, now: { now })
        let view = MenuView(store: store, actions: .none)
            .background(Color(nsColor: .windowBackgroundColor))
            .environment(\.colorScheme, .light)
        let r = ImageRenderer(content: view)
        r.scale = 2
        guard let cg = r.cgImage else { print("failed: \(name)"); continue }
        let rep = NSBitmapImageRep(cgImage: cg)
        let url = outDir.appendingPathComponent("\(name).png")
        try? rep.representation(using: .png, properties: [:])?.write(to: url)
        print("wrote \(url.path)")
    }
}
typealias SetupFixture = (String, SetupCoordinator)
@MainActor func setupFixtures() -> [SetupFixture] {
    let key = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567"
    return [
        ("setup-destination", .fixture(step: .destination, serverURL: "https://backup.example.com")),
        ("setup-password", .fixture(step: .challenge("password"), answer: "hunter22",
                                    errorMessage: "That password didn't work. Please try again.")),
        ("setup-code", .fixture(step: .challenge("totp"), answer: "482")),
        ("setup-folders", .fixture(step: .folders, folders: ["/Users/me", "/Volumes/Photos/Family"])),
        ("setup-recovery-key", .fixture(step: .recoveryKey, recoveryKey: key, recoveryConfirmed: true)),
        ("setup-done", .fixture(step: .done)),
        ("setup-done-backblaze", .fixture(step: .done, choice: .backblaze)),
    ]
}

@MainActor func renderSetup() {
    let outDir = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? "snapshots")
    for (name, coordinator) in setupFixtures() {
        let view = SetupView(setup: coordinator)
            .background(Color(nsColor: .windowBackgroundColor))
            .environment(\.colorScheme, .light)
            .environment(\.glazeSnapshotMode, true)
        let r = ImageRenderer(content: view)
        r.scale = 2
        guard let cg = r.cgImage else { print("failed: \(name)"); continue }
        let url = outDir.appendingPathComponent("\(name).png")
        try? NSBitmapImageRep(cgImage: cg).representation(using: .png, properties: [:])?.write(to: url)
        print("wrote \(url.path)")
    }
}
MainActor.assumeIsolated { render(); renderSetup() }
