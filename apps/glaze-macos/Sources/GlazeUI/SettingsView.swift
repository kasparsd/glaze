import SwiftUI
import GlazeCore

/// Settings: a sidebar with Glaze's own Updates, then each backup, and the selected one beside it.
/// Add Backup is in the toolbar; Remove Backup is in the backup's form and its row's context menu,
/// not at the bottom of the sidebar (HIG: Settings, Sidebars). Setup opens in its own window.
public struct SettingsView: View {
    @ObservedObject var store: StatusStore
    @ObservedObject var updates: UpdateController
    let version: String
    @State private var removing: BackupStatus?
    @State private var showsUpdates = false
    @Environment(\.openWindow) private var openWindow

    /// A sidebar row: one backup, or Updates.
    enum Pane: Hashable { case backup(String), updates }

    public init(store: StatusStore, updates: UpdateController? = nil, version: String = AppVersion.display(),
                showsUpdates: Bool = false) {
        self.store = store
        self.updates = updates ?? .none
        self.version = version
        _showsUpdates = State(initialValue: showsUpdates)
    }

    private var backups: [BackupStatus] { store.registeredBackups }
    private var selected: BackupStatus? { backups.first { $0.name == store.selectedBackup } ?? backups.first }

    private var selection: Binding<Pane?> {
        Binding(get: { showsUpdates ? .updates : selected.map { .backup($0.name) } },
                set: { pane in
                    switch pane {
                    case .updates: showsUpdates = true
                    case .backup(let name): showsUpdates = false; store.selectedBackup = name
                    case nil: break
                    }
                })
    }

    public var body: some View {
        NavigationSplitView {
            sidebar
        } detail: {
            if showsUpdates {
                UpdatesPage(updates: updates, version: version, now: store.now())
            } else if let backup = selected {
                BackupPage(store: store, backup: backup) { removing = backup }
                    .toolbar {
                        ToolbarItem(placement: .primaryAction) {
                            Button { store.requestSetup(.addBackup(copyingFoldersFrom: nil)) } label: {
                                Label("Add Backup", systemImage: "plus")
                            }
                            .help("Add Backup…")
                        }
                    }
            } else {
                empty
            }
        }
        .frame(width: 720, height: 500)
        // The menu opens a particular backup by selecting it.
        .onChange(of: store.selectedBackup) { _ in showsUpdates = false }
        // The buttons here ask for setup; its window takes it from there.
        .onChange(of: store.setupRequest) { request in
            if request != nil { openWindow(id: SetupWindow.id) }
        }
        .alert(removalTitle, isPresented: isRemoving, presenting: removing) { backup in
            if store.hasUnsavedRecoveryKey(for: backup.name) {
                Button("OK", role: .cancel) {}
            } else {
                Button("Remove", role: .destructive) { Task { await store.removeBackup(backup.name) } }
                Button("Cancel", role: .cancel) {}
            }
        } message: { backup in
            Text(store.hasUnsavedRecoveryKey(for: backup.name)
                 ? Strings.saveKeyBeforeRemovingDetail
                 : Strings.removeBackupDetail(backup))
        }
    }

    // MARK: Sidebar

    private var sidebar: some View {
        List(selection: selection) {
            // App-wide panes first, then the backups (as in the mock's Settings window).
            Label("Updates", systemImage: "arrow.down.circle").tag(Pane.updates)
            Section("Backups") {
                ForEach(backups) { backup in
                    HStack {
                        Label {
                            VStack(alignment: .leading, spacing: 1) {
                                Text(backup.displayName).lineLimit(1)
                                Text(backup.destinationName).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            }
                        } icon: {
                            Image(systemName: backup.isBackblaze ? "cloud" : "server.rack")
                        }
                        Spacer(minLength: 0)
                        if !backup.problems.isEmpty || backup.hasNoSources {
                            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                                .accessibilityLabel("Needs attention")
                        }
                    }
                    .tag(Pane.backup(backup.name))
                    .contextMenu {
                        Button("Remove Backup…", role: .destructive) { removing = backup }
                            .disabled(store.isWorking)
                    }
                }
            }
        }
        .navigationSplitViewColumnWidth(200)
        .glazeNoSidebarToggle()
    }

    private var removalTitle: String {
        guard let removing else { return "" }
        return store.hasUnsavedRecoveryKey(for: removing.name)
            ? Strings.recoveryKeyNotSavedTitle
            : "Remove “\(removing.displayName)”?"
    }

    private var isRemoving: Binding<Bool> {
        Binding(get: { removing != nil }, set: { if !$0 { removing = nil } })
    }

    private var empty: some View {
        GlazeEmptyState(title: "No backups", symbol: "externaldrive",
                        detail: store.pendingRecoveryKey == nil ? nil : Strings.recoveryKeyNotSavedTitle) {
            if store.pendingRecoveryKey != nil {
                Button("Show Recovery Key…") { store.requestSetup(.showRecoveryKey) }
            }
            Button("Set Up Glaze…") { store.requestSetup(.start) }
        }
        .navigationTitle("Glaze Settings")
    }
}

/// One backup: where it goes and what is in it, as sections of a grouped form.
struct BackupPage: View {
    @ObservedObject var store: StatusStore
    let backup: BackupStatus
    let remove: () -> Void

    var body: some View {
        Form {
            if store.pendingRecoveryKey != nil {
                // Findable here too, not only in the menu.
                Section {
                    LabeledContent {
                        Button("Show Recovery Key…") { store.requestSetup(.showRecoveryKey) }
                    } label: {
                        Label { Text(Strings.recoveryKeyNotSavedTitle) } icon: {
                            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                        }
                    }
                }
            }
            if !backup.problems.isEmpty {
                Section {
                    ForEach(backup.problemTexts(daemonWorking: store.report?.daemon?.isWorking == true), id: \.self) { text in
                        Label { Text(text) } icon: {
                            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                        }
                    }
                }
            }
            destination
            folders
            if let m = store.message, m.isError {
                Section { MessageLine(message: m) }
            }
            Section {
                HStack {
                    Button("Remove Backup…", role: .destructive, action: remove)
                        .disabled(store.isWorking)
                    Spacer(minLength: 0)
                    if store.isWorking { ProgressView().controlSize(.small) }
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle(backup.displayName)
    }

    private var destination: some View {
        Section {
            LabeledContent("Type", value: backup.isBackblaze ? "Backblaze" : "Glaze server")
            if !backup.isBackblaze { LabeledContent("Server", value: backup.destinationName) }
            LabeledContent("Account", value: backup.account ?? "—")
            LabeledContent(backup.isBackblaze ? "Last upload" : "Last backup", value: backup.lastActivityText(now: store.now()))
            if !backup.isBackblaze {
                LabeledContent("Recovery key") {
                    Button("New Recovery Key…") { store.requestSetup(.newRecoveryKey(backup: backup.name)) }
                        .disabled(backup.hasNoSources || backup.isMoved)
                }
            }
            Button("Copy to Another Destination…") { store.requestSetup(.addBackup(copyingFoldersFrom: backup.name)) }
                .disabled(backup.hasNoSources)
        } header: {
            Text("Destination")
        }
    }

    private var folders: some View {
        let others = store.registeredBackups.filter { $0.name != backup.name }
        return Section("Folders") {
            ForEach(backup.sources, id: \.self) { path in
                Label {
                    VStack(alignment: .leading, spacing: 1) {
                        Text((path as NSString).abbreviatingWithTildeInPath).lineLimit(1).truncationMode(.middle)
                        if let also = BackupStatus.overlap(of: path, in: others) {
                            Text(also).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                } icon: {
                    Image(systemName: path.hasPrefix("/Volumes/") ? "externaldrive" : "folder")
                }
            }
            if backup.hasNoSources { Text("No folders chosen").foregroundStyle(.secondary) }
            Button(backup.hasNoSources ? "Choose Folders…" : "Change Folders…") {
                store.requestSetup(backup.hasNoSources ? .finishSetup(backup: backup.name) : .editFolders(backup: backup.name))
            }
            .disabled(backup.isMoved)
        }
    }
}

/// Glaze's own updates (docs/approach/app-updates.md): Sparkle's settings as a grouped form. The
/// update window itself is Sparkle's.
struct UpdatesPage: View {
    @ObservedObject var updates: UpdateController
    let version: String
    let now: Date

    var body: some View {
        Form {
            Section {
                LabeledContent("Version", value: version)
                if case .unavailable(let reason) = updates.availability {
                    Text(reason).foregroundStyle(.secondary)
                } else {
                    Toggle("Check for updates automatically", isOn: Binding(
                        get: { updates.automaticallyChecksForUpdates }, set: { updates.setAutomaticallyChecks($0) }))
                    if updates.allowsAutomaticUpdates {
                        Toggle("Download and install updates automatically", isOn: Binding(
                            get: { updates.automaticallyDownloadsUpdates }, set: { updates.setAutomaticallyDownloads($0) }))
                            .disabled(!updates.automaticallyChecksForUpdates)
                    }
                    if let available = updates.availableUpdate {
                        LabeledContent("Available", value: "Glaze \(available.version)")
                    }
                    LabeledContent("Last checked") {
                        HStack {
                            Text(updates.lastCheckedText(now: now))
                            Button(updates.availableUpdate == nil ? "Check Now" : "Show Update…") { updates.checkForUpdates() }
                                .disabled(!updates.canCheckForUpdates)
                        }
                    }
                }
            } footer: {
                if updates.isAvailable {
                    Text(Strings.updatesFooter).font(.footnote).foregroundStyle(.secondary)
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle("Updates")
    }
}
