import SwiftUI
import AppKit
import GlazeCore

/// The "Restore Files" window, built from standard components so the system draws the chrome:
/// a `NavigationSplitView` (sidebar: the backed-up folders; detail: a `Table` of files) with real
/// toolbar items (back, forward, backup picker, refresh, details), `.searchable` for the system
/// search field, `.navigationTitle`, and an `.inspector` for the selected file's versions and the
/// Restore button. Liquid Glass on macOS 26 comes from those components; nothing is drawn by hand.
public struct RestoreBrowserView: View {
    @ObservedObject var model: RestoreBrowserModel
    let backups: [BackupStatus]
    let chooseFolder: @MainActor (URL) -> URL?
    @State private var showDetails = true
    @State private var columns: NavigationSplitViewVisibility

    public init(model: RestoreBrowserModel, backups: [BackupStatus],
                chooseFolder: @escaping @MainActor (URL) -> URL? = RestoreDestinationPicker.choose) {
        self.model = model; self.backups = backups; self.chooseFolder = chooseFolder
        // One backed-up folder needs no sidebar; it is one click away in the toolbar when wanted.
        _columns = State(initialValue: model.roots.count > 1 ? .all : .detailOnly)
    }

    public var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            sidebar
                .navigationSplitViewColumnWidth(min: 160, ideal: 200, max: 280)
        } detail: {
            listPane
                .frame(minWidth: 380, maxHeight: .infinity)
                .glazeInspector(isPresented: $showDetails) {
                    RestoreInspector(model: model, chooseFolder: chooseFolder)
                }
                .navigationTitle(model.title)
                .searchable(text: $model.search, placement: .toolbar, prompt: "Search by file name")
                .toolbar { toolbar }
        }
        .frame(minWidth: 720, minHeight: 440)
    }

    // MARK: Sidebar

    /// The folder (or "all folders") the list is showing; picking one opens it.
    private var sidebarSelection: Binding<String?> {
        Binding(get: {
            guard let folder = model.folder else { return model.roots.count > 1 ? "" : nil }
            return model.roots.first { CanonicalPath.contains(root: $0, path: folder) } ?? folder
        }, set: { new in
            guard let new else { return }
            if new.isEmpty { model.openTop() } else { model.open(new) }
        })
    }

    private var sidebar: some View {
        List(selection: sidebarSelection) {
            Section("Folders") {
                if model.roots.count > 1 {
                    Label("All Folders", systemImage: "externaldrive").tag("")
                }
                ForEach(model.roots, id: \.self) { root in
                    Label(model.displayName(root), systemImage: "folder").tag(root)
                }
            }
        }
        .listStyle(.sidebar)
    }

    // MARK: Toolbar

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            Button { model.goBack() } label: { Label("Back", systemImage: "chevron.backward") }
                .disabled(!model.canGoBack).help("Go back")
            Button { model.goForward() } label: { Label("Forward", systemImage: "chevron.forward") }
                .disabled(!model.canGoForward).help("Go forward")
        }
        ToolbarItem(placement: .automatic) {
            if model.backupNames.count > 1 {
                Picker("Backup", selection: Binding(get: { model.backup },
                                                    set: { model.choose(backup: $0, backups: backups) })) {
                    ForEach(model.backupNames, id: \.self) { name in
                        Text(backups.first { $0.name == name }?.displayName ?? name).tag(name)
                    }
                }
                .pickerStyle(.menu).help("Which backup to restore from")
            }
        }
        ToolbarItem(placement: .automatic) {
            Button { model.reload() } label: { Label("Refresh", systemImage: "arrow.clockwise") }
                .help("Look at the backup again")
        }
        ToolbarItem(placement: .primaryAction) {
            Button { showDetails.toggle() } label: { Label("Details", systemImage: "sidebar.trailing") }
                .help(showDetails ? "Hide details" : "Show details")
        }
    }

    // MARK: List

    @ViewBuilder private var listPane: some View {
        if model.backupNames.isEmpty {
            GlazeEmptyState(title: "No backup to restore from", symbol: "externaldrive.badge.xmark",
                            detail: "Restoring works with backups on your Glaze server.")
        } else if let error = model.loadError {
            GlazeEmptyState(title: "Couldn't read the backup", symbol: "exclamationmark.triangle.fill", detail: error) {
                Button("Try Again") { model.reload() }.buttonStyle(.bordered)
            }
        } else if model.rows.isEmpty {
            if model.isLoading {
                VStack(spacing: 10) {
                    ProgressView()
                    Text("Looking through your backup…").foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if model.isSearching {
                GlazeEmptyState(title: "No files named “\(model.search)”", symbol: "magnifyingglass",
                                detail: model.folder == nil ? nil : "Searching in \(model.title) and the folders inside it.")
            } else {
                GlazeEmptyState(title: "Nothing here", symbol: "tray", detail: "This folder has no backed-up files.")
            }
        } else {
            Table(model.sortedRows, selection: $model.selection, sortOrder: $model.sortOrder) {
                TableColumn("Name", value: \.name) { row in RestoreNameCell(row: row) }
                TableColumn("Date Modified", value: \.sortDate) { row in
                    if let m = row.file?.modified { Text(Strings.dateOnly(m)).foregroundStyle(.secondary) }
                }
                .width(min: 90, ideal: 110, max: 140)
                TableColumn("Size", value: \.sortSize) { row in
                    switch row.kind {
                    case .folder(let n): Text(Strings.plural(n, "file", "files")).foregroundStyle(.secondary)
                    case .file(let f): Text(Strings.fileSize(f.size)).foregroundStyle(.secondary)
                    }
                }
                .width(min: 70, ideal: 80, max: 110)
            }
            // Double-click or Return opens a folder, like Finder's list view; a file just stays selected.
            .contextMenu(forSelectionType: String.self) { ids in
                if let row = row(in: ids) {
                    if let file = row.file {
                        Button("Restore") {
                            model.selection = row.id
                            Task { await model.restoreSelected() }
                        }
                        .disabled(!file.canRestore || model.isRestoring)
                    } else {
                        Button("Open") { model.open(row.path) }
                    }
                }
            } primaryAction: { ids in
                if let row = row(in: ids), row.isFolder { model.open(row.path) }
            }
            .overlay(alignment: .top) { if model.isLoading { ProgressView().controlSize(.small).padding(8) } }
        }
    }

    private func row(in ids: Set<String>) -> RestoreBrowserModel.Row? {
        ids.first.flatMap { id in model.rows.first { $0.id == id } }
    }
}

// MARK: - Rows

struct RestoreNameCell: View {
    let row: RestoreBrowserModel.Row

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: row.isFolder ? "folder.fill" : "doc.fill")
                .foregroundStyle(row.isFolder ? Color.accentColor : Color.secondary)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(row.name).lineLimit(1).truncationMode(.middle)
                    if row.isDeleted { Label("Deleted", systemImage: "trash").font(.caption).foregroundStyle(.secondary) }
                    if let f = row.file, !f.canRestore {
                        Text("Not backed up yet").font(.caption).foregroundStyle(.secondary)
                    }
                }
                if let parent = row.parent {
                    Text(parent).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.head)
                }
            }
        }
        .opacity(row.isDeleted ? 0.7 : 1)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(accessibilityText)
    }

    private var accessibilityText: String {
        var parts = [row.name]
        if row.isFolder { parts.append("folder") }
        if row.isDeleted { parts.append("deleted from your Mac") }
        return parts.joined(separator: ", ")
    }
}

// MARK: - Inspector

/// The selected file: its versions, where it will be restored, and the Restore button.
struct RestoreInspector: View {
    @ObservedObject var model: RestoreBrowserModel
    let chooseFolder: @MainActor (URL) -> URL?

    var body: some View {
        Form {
            if let file = model.selectedFile { fileSections(file) } else { hint }
            destination
            if let o = model.outcome { outcome(o) }
        }
        .formStyle(.grouped)
        .safeAreaInset(edge: .bottom) {
            HStack {
                Spacer()
                Button(model.isRestoring ? "Restoring…" : "Restore") { Task { await model.restoreSelected() } }
                    .buttonStyle(.borderedProminent).controlSize(.large)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!model.canRestore)
            }
            .padding(.horizontal, 16).padding(.vertical, 12)
        }
    }

    private var hint: some View {
        Section {
            Text("Open folders to find it, or search by name. Choose a file to see its versions.")
                .foregroundStyle(.secondary)
        } header: { Text("Get a file back") }
    }

    @ViewBuilder private func fileSections(_ file: RestorableFile) -> some View {
        Section {
            Text(file.name).font(.headline).textSelection(.enabled)
            if file.isDeleted {
                Label("You deleted this from your Mac. The backup still has it.", systemImage: "trash")
                    .foregroundStyle(.secondary)
            }
        }
        if file.canRestore {
            Section(file.versions.count == 1 ? "Version" : "Versions") {
                Picker("Version", selection: Binding(get: { model.chosenVersion?.uploadedAt },
                                                     set: { model.selectedVersion = $0 })) {
                    ForEach(Array(file.versions.enumerated()), id: \.element) { index, v in
                        VStack(alignment: .leading, spacing: 1) {
                            Text(Strings.dateTime(v.date))
                            Text(index == 0 ? "Latest · \(Strings.fileSize(v.size))" : Strings.fileSize(v.size))
                                .font(.caption).foregroundStyle(.secondary)
                        }
                        .tag(Optional(v.uploadedAt))
                        .accessibilityLabel("\(Strings.dateTime(v.date)), \(index == 0 ? "latest, " : "")\(Strings.fileSize(v.size))")
                    }
                }
                .pickerStyle(.radioGroup).labelsHidden()
            }
        } else {
            Section {
                Text("This file hasn't been backed up yet, so there's nothing to restore.").foregroundStyle(.secondary)
            }
        }
    }

    private var destination: some View {
        Section("Restore to") {
            LabeledContent {
                Button("Change…") {
                    if let url = chooseFolder(model.destinationFolder) { model.destinationFolder = url }
                }
            } label: {
                Label(model.destinationDisplay, systemImage: "folder").lineLimit(2).truncationMode(.middle)
            }
        }
    }

    private func outcome(_ o: RestoreBrowserModel.Outcome) -> some View {
        Section {
            Label(o.text, systemImage: o.isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                .foregroundStyle(o.isError ? Color.orange : Color.green)
                .textSelection(.enabled)
            if let url = o.restoredURL, !o.isError {
                Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([url]) }
            }
        }
    }
}

public enum RestoreDestinationPicker {
    /// A folder to restore into; can create one.
    @MainActor public static func choose(current: URL) -> URL? {
        NSApp.activate(ignoringOtherApps: true)
        let p = NSOpenPanel()
        p.title = "Restore To"
        p.prompt = "Choose"
        p.canChooseFiles = false
        p.canChooseDirectories = true
        p.canCreateDirectories = true
        p.allowsMultipleSelection = false
        var dir = current
        while !FileManager.default.fileExists(atPath: dir.path), dir.path != "/" { dir.deleteLastPathComponent() }
        p.directoryURL = dir
        return p.runModal() == .OK ? p.url : nil
    }
}
