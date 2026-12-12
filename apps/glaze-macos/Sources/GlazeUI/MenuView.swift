import SwiftUI
import AppKit
import GlazeCore

/// The menu bar extra's menu: `MenuBarExtra` in `.menu` style, so every row is a system menu item
/// (HIG: The menu bar). Status lines are disabled items; the rest are `Button`, `Toggle` and `Divider`.
public struct MenuView: View {
    @ObservedObject var store: StatusStore
    @ObservedObject var updates: UpdateController
    @ObservedObject var license: LicenseController
    let actions: MenuActions

    public init(store: StatusStore, actions: MenuActions, updates: UpdateController? = nil, license: LicenseController? = nil) {
        self.store = store
        self.actions = actions
        self.updates = updates ?? .none
        self.license = license ?? .none
    }

    private var backups: [BackupStatus] { store.registeredBackups }
    /// With more than one, each row says where it goes and managing them moves to Settings.
    private var several: Bool { backups.count > 1 }
    private var now: Date { store.now() }
    private var working: Bool { store.report?.daemon?.isWorking == true }
    private var status: MenuStatus {
        MenuStatus(overall: store.overall, backups: backups, daemonWorking: working, now: now)
    }

    public var body: some View {
        let status = status
        // At most two lines before the backups: what is going on, and a detail only when it adds something.
        StatusItem(store.overall.headline, symbol: store.overall.symbolName)
        if let detail = status.detail { StatusItem(detail) }
        ForEach(status.rows) { row in
            backupRow(row)
        }
        // Results and notes of the moment, one line each.
        if store.updateNeeded { StatusItem(Strings.updateGlazeMenuNote, symbol: "arrow.down.circle") }
        // A bzclient error can be several lines; show what it says rather than a generic failure.
        if let m = store.message { StatusItem(m.text, symbol: m.isError ? "xmark.octagon.fill" : "checkmark.circle") }

        Divider()
        primaryItem
        if store.overall == .needsFullDiskAccess {
            Button("Back Up Now", action: actions.backUpNow).disabled(!store.canAct)
        }
        if showsPauseToggle {
            Toggle("Pause Backups", isOn: Binding(get: { store.isPaused }, set: { _ in actions.togglePause() }))
                .disabled(!store.canAct)
        }
        if store.pendingRecoveryKey != nil {
            Button("Show Recovery Key…") { open(.showRecoveryKey) }
        }
        Button("Restore Files…", action: actions.restoreFile).disabled(store.glazeBackups.isEmpty)

        Divider()
        // Always here: an app with no Dock icon has no other obvious way in (HIG: Settings).
        // While unregistered: one quiet line that opens Settings › License. Nothing is locked.
        if license.isAvailable, license.state.showsMarking {
            Button(Strings.licenseMenuItem) { license.requestFocus() }
        }
        Button("Settings…") { showSettings(nil) }.keyboardShortcut(",", modifiers: .command)
        // Only while an update is waiting: Settings › Updates has the check itself.
        if updates.isAvailable, updates.phase.offer != nil {
            Button(updates.menuItemTitle) { updates.requestFocus() }
        }
        if updates.updatedFrom != nil, !updates.whatsNew.isEmpty {
            Button("What’s New in Glaze \(updates.currentVersion)…") { updates.requestFocus() }
        }
        Button("Quit Glaze", action: actions.quit).keyboardShortcut("q", modifiers: .command)
    }

    /// One backup, one line: its name and what it is doing. With several, the line opens that backup
    /// in Settings. Problems that aren't the headline's own come under it, one line each.
    @ViewBuilder private func backupRow(_ row: MenuStatus.Row) -> some View {
        if several {
            Button(row.title) { showSettings(row.id) }
        } else {
            StatusItem(row.title, width: 72)
        }
        ForEach(row.problems, id: \.self) { p in
            StatusItem(p, symbol: "exclamationmark.triangle.fill")
        }
        // An unplugged drive is expected: no warning symbol.
        ForEach(row.absentDrives, id: \.self) { t in
            StatusItem(t, symbol: "externaldrive")
        }
    }

    /// Pause is a checkmark item while backups run or are paused; the states that can't back up have no use for it.
    private var showsPauseToggle: Bool {
        switch store.overall {
        case .notSetUp, .needsSetupFinish, .movedToAnotherMac, .daemonStopped: return false
        default: return true
        }
    }

    // MARK: Actions that open the setup window with a purpose

    private func open(_ request: SetupRequest) {
        store.requestSetup(request)
        actions.openSetup()
    }

    private func showSettings(_ backup: String?) {
        if let backup { store.selectedBackup = backup }
        actions.openSettings()
    }

    /// Never start a daemon for a backup with no folders: finish setting it up instead.
    private func startOrFinish() {
        if let unfinished = store.incompleteBackup { open(.finishSetup(backup: unfinished.name)) }
        else { actions.startService() }
    }

    @ViewBuilder private var primaryItem: some View {
        if store.overall == .notSetUp {
            Button("Set Up Glaze…", action: actions.openSetup)
        } else if case .needsSetupFinish(let name) = store.overall {
            Button("Finish Setting Up Glaze…") { open(.finishSetup(backup: name)) }
        } else if case .movedToAnotherMac(let name) = store.overall {
            Button("Take Over Backup…") { actions.takeOver(name) }.disabled(!store.canTakeOver)
        } else if store.overall == .daemonStopped {
            Button(store.isWorking ? "Starting…" : "Start Glaze Backups", action: startOrFinish)
                .disabled(!store.canStartService)
        } else if store.overall == .needsFullDiskAccess {
            Button(Strings.accessMenuItem) { open(.fullDiskAccess) }
        } else if store.isPaused {
            Button("Resume Backups", action: actions.togglePause).disabled(!store.canAct)
        } else {
            Button(store.isWorking ? "Working…" : "Back Up Now", action: actions.backUpNow).disabled(!store.canAct)
        }
    }
}

// MARK: - Pieces

/// A line of status in the menu: a disabled item, wrapped onto more items when it is long. The
/// symbol (each state has its own shape) goes on the first.
struct StatusItem: View {
    let text: String
    let symbol: String?
    let width: Int

    init(_ text: String, symbol: String? = nil, width: Int = 56) { self.text = text; self.symbol = symbol; self.width = width }

    var body: some View {
        ForEach(Array(Strings.menuLines(text, width: width).enumerated()), id: \.offset) { index, line in
            Button {} label: {
                if index == 0, let symbol { Label(line, systemImage: symbol) } else { Text(line) }
            }
            .disabled(true)
        }
    }
}

struct MessageLine: View {
    let message: StatusStore.Message
    var body: some View {
        Label {
            // A bzclient error can be several lines; show what it says rather than a generic failure.
            Text(message.text).font(.callout).lineLimit(message.isError ? 8 : 3)
                .textSelection(.enabled)
        } icon: {
            Image(systemName: message.isError ? "xmark.octagon.fill" : "checkmark.circle")
                .foregroundStyle(message.isError ? Color.red : Color.green)
        }
    }
}
