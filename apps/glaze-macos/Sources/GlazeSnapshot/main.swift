import SwiftUI
import AppKit
import GlazeCore
import GlazeUI

// Renders the menu for fixture states to PNGs: `swift run GlazeSnapshot [outdir]`.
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
                     sources: home, files: 98000, uploaded: 98000, lastBackupAt: at(1500))]), nil),
    ("full-disk-access", report(DaemonInfo(), [
        BackupStatus(name: "Mum's MacBook", sources: home, files: 120345, uploaded: 90000, pending: 30345,
                     lastBackupAt: at(3600),
                     health: [HealthProblem(condition: "unreadable", detail: "1,204 files can't be read (Operation not permitted)"),
                              HealthProblem(condition: "pending", detail: "30345 files waiting")])]), nil),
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
MainActor.assumeIsolated { render() }
