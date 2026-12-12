import SwiftUI
import GlazeCore

/// Settings: a sidebar with Glaze's own Updates, then each backup, and the selected one beside it.
/// Add Backup… is the row under the backups; Remove Backup is in the backup's form and its row's
/// context menu, not at the bottom of the sidebar (HIG: Settings, Sidebars). Setup opens in its own
/// window. The window's title is the selected pane's.
public struct SettingsView: View {
    public static let windowID = "settings"

    @ObservedObject var store: StatusStore
    @ObservedObject var updates: UpdateController
    @ObservedObject var license: LicenseController
    let version: String
    let licenseDraft: LicenseDraft?
    /// The window's height; a snapshot of a long page passes a taller one.
    let height: CGFloat
    @State private var removing: BackupStatus?
    @State private var showsUpdates = false
    @State private var showsLicense = false
    @FocusState private var sidebarFocused: Bool
    @Environment(\.openWindow) private var openWindow

    /// A sidebar row: one backup, or Updates.
    enum Pane: Hashable { case backup(String), updates, license }

    public init(store: StatusStore, updates: UpdateController? = nil, license: LicenseController? = nil,
                version: String = AppVersion.display(), showsUpdates: Bool = false, showsLicense: Bool = false,
                licenseDraft: LicenseDraft? = nil, height: CGFloat = 520) {
        self.licenseDraft = licenseDraft
        self.height = height
        self.store = store
        self.updates = updates ?? .none
        self.license = license ?? .none
        self.version = version
        _showsUpdates = State(initialValue: showsUpdates)
        _showsLicense = State(initialValue: showsLicense)
    }

    private var backups: [BackupStatus] { store.registeredBackups }
    private var selected: BackupStatus? { backups.first { $0.name == store.selectedBackup } ?? backups.first }

    private var selection: Binding<Pane?> {
        Binding(get: { showsLicense ? .license : showsUpdates ? .updates : selected.map { .backup($0.name) } },
                set: { pane in
                    switch pane {
                    case .updates: showsUpdates = true; showsLicense = false
                    case .license: showsLicense = true; showsUpdates = false
                    case .backup(let name): showsUpdates = false; showsLicense = false; store.selectedBackup = name
                    case nil: break
                    }
                })
    }

    public var body: some View {
        NavigationSplitView {
            sidebar
        } detail: {
            if showsLicense {
                LicensePage(license: license, draft: licenseDraft)
            } else if showsUpdates {
                UpdatesPage(updates: updates, version: version, now: store.now())
            } else if let backup = selected {
                BackupPage(store: store, backup: backup) { removing = backup }
            } else {
                empty
            }
        }
        .frame(width: 760, height: height)
        // Keyboard focus starts on the list, as in System Settings, not on the page's first button.
        .defaultFocus($sidebarFocused, true)
        // The menu opens a particular backup by selecting it.
        .onChange(of: store.selectedBackup) { _ in showsUpdates = false; showsLicense = false }
        // The menu's update items and a critical update open this pane.
        .onAppear { if updates.consumeFocus() { showsUpdates = true; showsLicense = false } }
        .onChange(of: updates.focusRequests) { _ in if updates.consumeFocus() { showsUpdates = true; showsLicense = false } }
        // The menu's Unregistered item and a glaze://license link open Settings › License.
        .onAppear { if license.consumeFocus() { showsLicense = true; showsUpdates = false } }
        .onChange(of: license.focusRequests) { _ in if license.consumeFocus() { showsLicense = true; showsUpdates = false } }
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
            if license.isAvailable { Label("License", systemImage: "heart").tag(Pane.license) }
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
                // Right under the list it adds to, and named (HIG: Sidebars, no key actions at the
                // bottom edge). With no backup yet, the page offers Set Up Glaze… instead.
                if !backups.isEmpty {
                    Button { store.requestSetup(.addBackup(copyingFoldersFrom: nil)) } label: {
                        Label("Add Backup…", systemImage: "plus")
                    }
                    .buttonStyle(.borderless)
                }
            }
        }
        .focused($sidebarFocused)
        // After the window is key: set any earlier, AppKit moves focus to the first button.
        .onAppear { DispatchQueue.main.async { sidebarFocused = true } }
        .glazeNoSidebarToggle()
        .navigationSplitViewColumnWidth(min: 220, ideal: 220, max: 220)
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
            Button("Open Logs…") { MenuActions.openLogs(dataDirectory: store.dataDirectory) }
        }
        .navigationTitle("Glaze Settings")
    }
}

/// One backup: where it goes and what is in it, as sections of a grouped form.
struct BackupPage: View {
    @ObservedObject var store: StatusStore
    let backup: BackupStatus

    /// Problems other than Full Disk Access, which has its own row.
    private var otherProblemTexts: [String] {
        backup.activeProblems(daemonWorking: store.report?.daemon?.isWorking == true)
            .filter { !$0.isFullDiskAccess }
            .map { $0.text(backblaze: backup.isBackblaze) }
    }
    let remove: () -> Void
    @State private var selectedFolder: String?
    @State private var removingFolder: String?
    @State private var folderNotes: [String] = []

    var body: some View {
        Form {
            if store.pendingRecoveryKey != nil {
                // Findable here too, not only in the menu.
                Section {
                    NoticeRow(.attention, Strings.recoveryKeyNotSavedTitle) {
                        Button("Show Recovery Key…") { store.requestSetup(.showRecoveryKey) }
                    }
                }
            }
            if !backup.problems.isEmpty {
                Section {
                    // Full Disk Access gets its own row with the way to fix it.
                    if backup.hasPermissionProblem {
                        NoticeRow(.attention, OverallState.needsFullDiskAccess.headline) {
                            Button(Strings.accessMenuItem) { store.requestSetup(.fullDiskAccess) }
                        }
                    }
                    ForEach(otherProblemTexts, id: \.self) { text in
                        NoticeLabel(.attention, text)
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
        .onChange(of: backup.name) { _ in selectedFolder = nil; folderNotes = [] }
        .alert("Stop backing up this folder?", isPresented: Binding(get: { removingFolder != nil },
                                                                    set: { if !$0 { removingFolder = nil } }),
               presenting: removingFolder) { path in
            Button("Remove", role: .destructive) { removeFolder(path) }
            Button("Cancel", role: .cancel) {}
        } message: { path in
            Text(Strings.removeFolderDetail(path, backup: backup))
        }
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
            LabeledContent("Logs") {
                Button("Open Logs…") { MenuActions.openLogs(dataDirectory: store.dataDirectory) }
            }
            Button("Copy to Another Destination…") { store.requestSetup(.addBackup(copyingFoldersFrom: backup.name)) }
                .disabled(backup.hasNoSources)
        } header: {
            Text("Destination")
        }
    }

    /// The standard editable list (HIG: Lists and tables): + adds folders, − removes the selected one.
    /// Each change is saved at once with `sources set`; nothing here waits for a Save button.
    private var folders: some View {
        let others = store.registeredBackups.filter { $0.name != backup.name }
        let canEdit = !backup.isMoved && !store.isWorking
        return Section {
            if backup.hasNoSources {
                // Setup stopped before any folder was chosen: finishing it also starts the service.
                Text("No folders chosen").foregroundStyle(.secondary)
                Button("Choose Folders…") { store.requestSetup(.finishSetup(backup: backup.name)) }
                    .disabled(backup.isMoved)
            } else {
                List(selection: $selectedFolder) {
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
                        .tag(path)
                    }
                }
                // The form's group is already the frame; a second border would double it.
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
                .frame(height: folderListHeight(others))
                .accessibilityLabel("Folders in this backup")
                HStack(spacing: 6) {
                    Button { addFolders() } label: { Image(systemName: "plus") }
                        .help("Add Folder…")
                        .accessibilityLabel("Add Folder")
                        .disabled(!canEdit)
                    Button { if let f = selectedFolder { removingFolder = f } } label: { Image(systemName: "minus") }
                        .help(backup.sources.count <= 1 ? Strings.foldersFooter.lastFolder : "Remove Folder…")
                        .accessibilityLabel("Remove Folder")
                        .disabled(!canEdit || selectedFolder == nil || backup.sources.count <= 1)
                    Spacer(minLength: 0)
                    if store.isWorking { ProgressView().controlSize(.small) }
                }
                .buttonStyle(.borderless)
                .labelStyle(.iconOnly)
                ForEach(folderNotes, id: \.self) { NoticeLabel(.attention, $0) }
            }
        } header: {
            Text("Folders")
        } footer: {
            if !backup.hasNoSources {
                FormFooter([backup.isBackblaze ? Strings.foldersFooter.backblaze : Strings.foldersFooter.backup,
                            backup.sources.count <= 1 ? Strings.foldersFooter.lastFolder : nil]
                    .compactMap { $0 }.joined(separator: " "))
            }
        }
    }

    /// Fits the rows (two-line ones are taller), scrolling after five.
    private func folderListHeight(_ others: [BackupStatus]) -> CGFloat {
        backup.sources.prefix(5).reduce(4) { height, path in
            height + (BackupStatus.overlap(of: path, in: others) == nil ? 26 : 38)
        }
    }

    private func addFolders() {
        let target = backup
        FolderPicker.choose { picked in
            Task { folderNotes = await store.addFolders(picked, to: target) }
        }
    }

    private func removeFolder(_ path: String) {
        selectedFolder = nil
        folderNotes = []
        Task { await store.setSources(backup.sources.filter { $0 != path }, backup: backup.name) }
    }
}
