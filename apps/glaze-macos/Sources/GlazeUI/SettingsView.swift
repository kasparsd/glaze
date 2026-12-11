import SwiftUI
import GlazeCore

/// Settings: a sidebar with each backup and the selected one beside it. Add Backup is in the toolbar;
/// Remove Backup is in the backup's form and its row's context menu, not at the bottom of the sidebar
/// (HIG: Settings, Sidebars). Setup runs in a sheet over this window.
public struct SettingsView: View {
    @ObservedObject var store: StatusStore
    let makeSetup: () -> SetupCoordinator
    @State private var setup: SetupCoordinator?
    @State private var removing: BackupStatus?

    /// `makeSetup` gives each run of the setup sheet its own coordinator.
    public init(store: StatusStore, makeSetup: @escaping () -> SetupCoordinator) {
        self.store = store
        self.makeSetup = makeSetup
    }

    private var backups: [BackupStatus] { store.registeredBackups }
    private var selected: BackupStatus? { backups.first { $0.name == store.selectedBackup } ?? backups.first }

    public var body: some View {
        NavigationSplitView {
            sidebar
        } detail: {
            if let backup = selected {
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
        .onAppear(perform: showRequestedSetup)
        .onChange(of: store.setupRequest) { _ in showRequestedSetup() }
        .sheet(item: $setup, onDismiss: setupClosed) { coordinator in
            SetupView(setup: coordinator, onClose: { close(coordinator) })
                .interactiveDismissDisabled()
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

    // MARK: Setup sheet

    private func showRequestedSetup() {
        guard let request = store.setupRequest else { return }
        store.clearSetupRequest()
        // One sheet at a time: a request while it is up changes nothing.
        guard setup == nil else { return }
        let coordinator = makeSetup()
        let resumed = coordinator.resume(report: store.report, request: request, pending: store.pendingRecoveryKey)
        // With no backup yet there is always something to do: signing in.
        guard resumed || backups.isEmpty else { return }
        setup = coordinator
        store.setSetupVisible(true)
    }

    /// Finished or cancelled. A backup that got as far as signing in is registered, so show it.
    private func close(_ coordinator: SetupCoordinator) {
        if coordinator.registration != nil, let name = coordinator.backupInUse { store.selectedBackup = name }
        coordinator.reset()
        setup = nil
    }

    private func setupClosed() {
        store.setSetupVisible(false)
        Task { await store.refresh() }
    }

    // MARK: Sidebar

    private var sidebar: some View {
        List(selection: Binding(get: { selected?.name }, set: { store.selectedBackup = $0 })) {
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
                    .tag(backup.name)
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
            LabeledContent("Type", value: backup.isBackblaze ? "Backblaze (experimental)" : "Glaze server")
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
        } footer: {
            if let note = backup.destinationNote {
                Text(note).font(.callout).foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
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
