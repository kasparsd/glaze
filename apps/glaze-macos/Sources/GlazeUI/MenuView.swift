import SwiftUI
import AppKit
import GlazeCore

/// The menu bar extra's menu: `MenuBarExtra` in `.menu` style, so every row is a system menu item
/// (HIG: The menu bar). Status lines are disabled items; the rest are `Button`, `Toggle` and `Divider`.
public struct MenuView: View {
    @ObservedObject var store: StatusStore
    @ObservedObject var updates: UpdateController
    let actions: MenuActions

    public init(store: StatusStore, actions: MenuActions, updates: UpdateController? = nil) {
        self.store = store
        self.actions = actions
        self.updates = updates ?? .none
    }

    private var backups: [BackupStatus] { store.registeredBackups }
    /// With more than one, each row says where it goes and managing them moves to Settings.
    private var several: Bool { backups.count > 1 }
    private var now: Date { store.now() }
    private var working: Bool { store.report?.daemon?.isWorking == true }
    /// Folders and recovery key can be changed once a backup is fully set up.
    private var canEditBackup: Bool {
        guard !store.glazeBackups.isEmpty else { return false }
        if case .needsSetupFinish = store.overall { return false }
        if case .movedToAnotherMac = store.overall { return false } // not ours to change until taken over
        return true
    }

    public var body: some View {
        StatusItem(store.overall.headline, symbol: store.overall.symbolName)
        StatusItem(store.overall.detail(now: now))

        if !backups.isEmpty {
            ForEach(backups) { backup in
                Divider()
                rows(backup)
            }
        }

        if store.overall == .needsFullDiskAccess {
            Divider()
            StatusItem(Strings.fullDiskAccessHint)
        }
        if store.pendingRecoveryKey != nil || store.updateNeeded || store.message != nil || updates.menuNote != nil {
            Divider()
            if let note = updates.menuNote {
                StatusItem(note, symbol: updates.phase.offer == nil ? "sparkles" : "arrow.down.circle")
            }
            if store.pendingRecoveryKey != nil { StatusItem(Strings.recoveryKeyNotSavedTitle, symbol: "key.fill") }
            if store.updateNeeded { StatusItem(Strings.updateGlazeNote, symbol: "arrow.down.circle") }
            // A bzclient error can be several lines; show what it says rather than a generic failure.
            if let m = store.message { StatusItem(m.text, symbol: m.isError ? "xmark.octagon.fill" : "checkmark.circle") }
        }

        Divider()
        primaryItem
        if store.overall == .needsFullDiskAccess {
            Button("Back Up Now", action: actions.backUpNow).disabled(!store.canAct)
        }
        if showsPauseToggle {
            Toggle("Pause Backups", isOn: Binding(get: { store.isPaused }, set: { _ in actions.togglePause() }))
                .disabled(!store.canAct)
        }
        Button("Restore Files…", action: actions.restoreFile).disabled(store.glazeBackups.isEmpty)
        Button("Open Logs…", action: actions.openLogs)

        if store.pendingRecoveryKey != nil || several || canEditBackup {
            Divider()
            if store.pendingRecoveryKey != nil {
                Button("Show Recovery Key…") { open(.showRecoveryKey) }
            }
            if several {
                Button("Add Backup…") { open(.addBackup(copyingFoldersFrom: nil)) }
                Button("Manage Backups…") { showSettings(nil) }
            } else if canEditBackup {
                Button("Choose Folders…") { chooseFolders() }
                Button("New Recovery Key…") { newRecoveryKey() }
            }
        }

        Divider()
        // Always here: an app with no Dock icon has no other obvious way in (HIG: Settings).
        Button("Settings…") { showSettings(nil) }.keyboardShortcut(",", modifiers: .command)
        // Both open Settings › Updates, where updates are decided (and a check shows its result).
        // Builds without an update feed have no update item.
        if updates.isAvailable {
            Button(updates.menuItemTitle) {
                if updates.phase.offer == nil { updates.checkForUpdates() }
                updates.requestFocus()
            }
            .disabled(updates.phase.offer == nil && !updates.canCheckForUpdates)
        }
        if updates.updatedFrom != nil, !updates.whatsNew.isEmpty {
            Button("What’s New in Glaze \(updates.currentVersion)…") { updates.requestFocus() }
        }
        Button("Quit Glaze", action: actions.quit).keyboardShortcut("q", modifiers: .command)
    }

    /// One backup: its name (which opens it in Settings when there are several), then what it is doing.
    @ViewBuilder private func rows(_ backup: BackupStatus) -> some View {
        if several {
            Button("\(backup.displayName) — \(backup.destinationName)") { showSettings(backup.name) }
        } else {
            StatusItem(backup.isBackblaze ? "\(backup.displayName) — Backblaze" : backup.displayName)
        }
        StatusItem(detailLine(backup))
        if working, backup.pending > 0, backup.files > 0 {
            StatusItem("\(max(0, backup.files - backup.pending) * 100 / backup.files)% done")
        }
        ForEach(backup.problemTexts(daemonWorking: working), id: \.self) { p in
            StatusItem(p, symbol: "exclamationmark.triangle.fill")
        }
        // An unplugged drive is expected: no warning symbol.
        ForEach(backup.absentDriveTexts, id: \.self) { t in
            StatusItem(t, symbol: "externaldrive")
        }
    }

    private func detailLine(_ backup: BackupStatus) -> String {
        let last = backup.lastBackupText(now: now)
        return [backup.isBackblaze ? last.replacingOccurrences(of: "Backed up", with: "Uploaded") : last, backup.pendingText]
            .compactMap { $0 }.joined(separator: " · ")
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

    private func chooseFolders() {
        guard let name = BackupChooser.choose(backups: store.glazeBackups, title: "Which backup?",
                                              message: "Choose the backup whose folders you want to change.") else { return }
        open(.editFolders(backup: name))
    }

    private func newRecoveryKey() {
        guard let name = BackupChooser.choose(backups: store.glazeBackups, title: "Which backup?",
                                              message: "Choose the backup to create a new recovery key for.") else { return }
        open(.newRecoveryKey(backup: name))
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

    init(_ text: String, symbol: String? = nil) { self.text = text; self.symbol = symbol }

    var body: some View {
        ForEach(Array(Strings.menuLines(text).enumerated()), id: \.offset) { index, line in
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
