import SwiftUI
import GlazeCore

/// Settings, with a tab per kind of setting as Mail has (HIG "Settings"). Only Backups exists so far:
/// nothing in the engine backs app-wide settings yet.
public struct SettingsView: View {
    @ObservedObject var store: StatusStore
    let open: (SetupRequest) -> Void

    /// `open` runs the setup window with a request.
    public init(store: StatusStore, open: @escaping (SetupRequest) -> Void) {
        self.store = store
        self.open = open
    }

    public var body: some View {
        TabView {
            BackupsSettings(store: store, open: open)
                .tabItem { Label("Backups", systemImage: "externaldrive") }
        }
        .frame(width: 660, height: 440)
    }
}

/// A list of backups with + and − under it, and the selected one beside it.
public struct BackupsSettings: View {
    public enum Page: Hashable { case destination, folders }

    @ObservedObject var store: StatusStore
    let open: (SetupRequest) -> Void
    @State private var page: Page
    @State private var removing: BackupStatus?

    public init(store: StatusStore, page: Page = .destination, open: @escaping (SetupRequest) -> Void) {
        self.store = store
        self.open = open
        _page = State(initialValue: page)
    }

    private var backups: [BackupStatus] { store.registeredBackups }
    private var selected: BackupStatus? { backups.first { $0.name == store.selectedBackup } ?? backups.first }

    public var body: some View {
        HStack(alignment: .top, spacing: 16) {
            sidebar.frame(width: 200)
            if let backup = selected {
                detail(backup)
            } else {
                empty
            }
        }
        .padding(16)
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

    private var removalTitle: String {
        guard let removing else { return "" }
        return store.hasUnsavedRecoveryKey(for: removing.name)
            ? Strings.recoveryKeyNotSavedTitle
            : "Remove “\(removing.displayName)”?"
    }

    private var isRemoving: Binding<Bool> {
        Binding(get: { removing != nil }, set: { if !$0 { removing = nil } })
    }

    private var sidebar: some View {
        VStack(spacing: 6) {
            List(selection: Binding(get: { selected?.name }, set: { store.selectedBackup = $0 })) {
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
                }
            }
            .listStyle(.bordered)
            HStack(spacing: 4) {
                Button { open(.addBackup(copyingFoldersFrom: nil)) } label: { Image(systemName: "plus").frame(width: 16, height: 16) }
                    .help("Add Backup…").accessibilityLabel("Add Backup")
                Button { removing = selected } label: { Image(systemName: "minus").frame(width: 16, height: 16) }
                    .help("Remove Backup…").accessibilityLabel("Remove Backup")
                    .disabled(selected == nil || store.isWorking)
                Spacer(minLength: 0)
                if store.isWorking { ProgressView().controlSize(.small) }
            }
        }
    }

    private func detail(_ backup: BackupStatus) -> some View {
        VStack(spacing: 8) {
            Picker("Section", selection: $page) {
                Text("Destination").tag(Page.destination)
                Text("Folders").tag(Page.folders)
            }
            .pickerStyle(.segmented).labelsHidden().fixedSize()
            Form {
                switch page {
                case .destination: destination(backup)
                case .folders: folders(backup)
                }
            }
            .formStyle(.grouped)
            if let m = store.message, m.isError {
                MessageLine(message: m).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    @ViewBuilder private func destination(_ backup: BackupStatus) -> some View {
        Section {
            LabeledContent("Type", value: backup.isBackblaze ? "Backblaze (experimental)" : "Glaze server")
            if !backup.isBackblaze { LabeledContent("Server", value: backup.destinationName) }
            LabeledContent("Account", value: backup.account ?? "—")
            LabeledContent(backup.isBackblaze ? "Last upload" : "Last backup", value: backup.lastActivityText(now: store.now()))
        } footer: {
            if let note = backup.destinationNote { Text(note) }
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
        Section {
            if !backup.isBackblaze {
                LabeledContent("Recovery key") {
                    Button("New Recovery Key…") { open(.newRecoveryKey(backup: backup.name)) }
                        .disabled(backup.hasNoSources || backup.isMoved)
                }
            }
            Button("Copy to Another Destination…") { open(.addBackup(copyingFoldersFrom: backup.name)) }
                .disabled(backup.hasNoSources)
        }
    }

    @ViewBuilder private func folders(_ backup: BackupStatus) -> some View {
        let others = backups.filter { $0.name != backup.name }
        Section {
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
                open(backup.hasNoSources ? .finishSetup(backup: backup.name) : .editFolders(backup: backup.name))
            }
            .disabled(backup.isMoved)
        }
    }

    private var empty: some View {
        VStack(spacing: 12) {
            Image(systemName: "externaldrive").font(.largeTitle).foregroundStyle(.secondary).accessibilityHidden(true)
            Text("No backups").font(.headline)
            Button("Set Up Glaze…") { open(.addBackup(copyingFoldersFrom: nil)) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
