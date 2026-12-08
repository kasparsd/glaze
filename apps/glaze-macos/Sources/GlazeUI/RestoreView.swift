import SwiftUI
import AppKit
import GlazeCore

/// The "Restore Files" window: browse what the backup holds (deleted files included), pick a
/// version, and bring a copy back to a folder. Native shape: a list, a detail pane, a toolbar with
/// back, a backup picker (several backups only) and a search field. Glass is the system's own on
/// macOS 26 (toolbar, buttons); the list and text stay on the window background.
public struct RestoreBrowserView: View {
    @ObservedObject var model: RestoreBrowserModel
    let backups: [BackupStatus]
    let chooseFolder: @MainActor (URL) -> URL?
    @Environment(\.glazeSnapshotMode) private var snapshot

    public init(model: RestoreBrowserModel, backups: [BackupStatus],
                chooseFolder: @escaping @MainActor (URL) -> URL? = RestoreDestinationPicker.choose) {
        self.model = model; self.backups = backups; self.chooseFolder = chooseFolder
    }

    public var body: some View {
        let content = HStack(spacing: 0) {
            listPane.frame(minWidth: 400, maxWidth: .infinity, maxHeight: .infinity)
            Divider()
            RestoreDetailPane(model: model, chooseFolder: chooseFolder)
                .frame(width: 280).frame(maxHeight: .infinity)
        }
        .frame(minWidth: 720, minHeight: 440)

        if snapshot { content } else {
            content
                .navigationTitle(model.title)
                .searchable(text: $model.search, placement: .toolbar, prompt: "Search by file name")
                .toolbar {
                    ToolbarItem(placement: .navigation) {
                        Button { model.goUp() } label: { Label("Back", systemImage: "chevron.left") }
                            .disabled(!model.canGoUp).help("Go to the enclosing folder")
                    }
                    ToolbarItem(placement: .automatic) {
                        if model.backupNames.count > 1 {
                            Picker("Backup", selection: Binding(get: { model.backup },
                                                                set: { model.choose(backup: $0, backups: backups) })) {
                                ForEach(model.backupNames, id: \.self) { Text($0).tag($0) }
                            }
                            .pickerStyle(.menu).help("Which backup to restore from")
                        }
                    }
                    ToolbarItem(placement: .automatic) {
                        Button { model.reload() } label: { Label("Refresh", systemImage: "arrow.clockwise") }
                            .help("Look at the backup again")
                    }
                }
        }
    }

    // MARK: List

    @ViewBuilder private var listPane: some View {
        if model.backupNames.isEmpty {
            RestoreEmptyState(symbol: "externaldrive.badge.xmark", title: "No backup to restore from",
                              detail: "Restoring works with backups on your Glaze server.")
        } else if let error = model.loadError {
            RestoreEmptyState(symbol: "exclamationmark.triangle.fill", title: "Couldn't read the backup", detail: error,
                              action: ("Try Again", { model.reload() }))
        } else if model.rows.isEmpty {
            if model.isLoading {
                RestoreEmptyState(symbol: nil, title: "Looking through your backup…", detail: nil)
            } else if model.isSearching {
                RestoreEmptyState(symbol: "magnifyingglass", title: "No files named “\(model.search)”",
                                  detail: model.folder == nil ? nil : "Searching in \(model.title) and the folders inside it.")
            } else {
                RestoreEmptyState(symbol: "tray", title: "Nothing here", detail: "This folder has no backed-up files.")
            }
        } else if snapshot {
            VStack(spacing: 0) {
                ForEach(model.rows.prefix(14)) { row in
                    RestoreRowView(row: row, selected: row.id == model.selection)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8).padding(.top, 6)
        } else {
            List(selection: $model.selection) {
                ForEach(model.rows) { row in
                    RestoreRowView(row: row, selected: false)
                        .tag(row.id)
                        .contentShape(Rectangle())
                        // A folder opens with one click, like the Files app; a file is selected.
                        .onTapGesture { if row.isFolder { model.open(row.path) } else { model.selection = row.id } }
                        .accessibilityAddTraits(row.isFolder ? .isButton : [])
                }
            }
            .listStyle(.inset)
            .overlay(alignment: .top) { if model.isLoading { ProgressView().controlSize(.small).padding(8) } }
        }
    }
}

// MARK: - Rows

struct RestoreRowView: View {
    let row: RestoreBrowserModel.Row
    let selected: Bool

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: row.isFolder ? "folder.fill" : "doc.fill")
                .foregroundStyle(row.isFolder ? Color.accentColor : Color.secondary)
                .font(.title3).frame(width: 26)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(row.name).lineLimit(1).truncationMode(.middle)
                    if row.isDeleted { Tag(text: "Deleted") }
                    if let f = row.file, !f.canRestore { Tag(text: "Not backed up yet") }
                }
                if let parent = row.parent {
                    Text(parent).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.head)
                }
            }
            Spacer(minLength: 8)
            switch row.kind {
            case .folder(let n):
                Text(Strings.plural(n, "file", "files")).font(.callout).foregroundStyle(.secondary)
                Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
            case .file(let f):
                if let m = f.modified { Text(Strings.dateOnly(m)).font(.callout).foregroundStyle(.secondary) }
                Text(Strings.fileSize(f.size)).font(.callout).foregroundStyle(.secondary)
                    .frame(minWidth: 62, alignment: .trailing)
            }
        }
        .foregroundStyle(row.isDeleted ? .secondary : .primary)
        .opacity(row.isDeleted ? 0.7 : 1)
        .padding(.vertical, 5).padding(.horizontal, 8)
        .background { if selected { RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color.accentColor.opacity(0.22)) } }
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

struct Tag: View {
    let text: String
    var body: some View {
        Text(text)
            .font(.caption2.weight(.medium)).foregroundStyle(.secondary)
            .padding(.horizontal, 6).padding(.vertical, 1)
            .background(Capsule().fill(Color.secondary.opacity(0.18)))
    }
}

struct RestoreEmptyState: View {
    let symbol: String?
    let title: String
    let detail: String?
    var action: (String, () -> Void)?
    @Environment(\.glazeSnapshotMode) private var snapshot

    var body: some View {
        VStack(spacing: 10) {
            if let symbol { Image(systemName: symbol).font(.system(size: 34)).foregroundStyle(.secondary) }
            else if snapshot { Image(systemName: "arrow.triangle.2.circlepath").font(.system(size: 30)).foregroundStyle(.secondary) }
            else { ProgressView() }
            Text(title).font(.headline)
            if let detail { Text(detail).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center) }
            if let (title, run) = action { SetupButton(title: title, kind: .secondary, action: run).padding(.top, 4) }
        }
        .padding(30)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

// MARK: - Detail pane

struct RestoreDetailPane: View {
    @ObservedObject var model: RestoreBrowserModel
    let chooseFolder: @MainActor (URL) -> URL?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let file = model.selectedFile { fileDetail(file) } else { hint }
            Spacer(minLength: 0)
            destination
        }
        .padding(18)
    }

    private var hint: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Get a file back").font(.headline)
            Text("Open folders to find it, or search by name. Choose a file to see its versions.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }

    @ViewBuilder private func fileDetail(_ file: RestorableFile) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(file.name).font(.headline).fixedSize(horizontal: false, vertical: true)
                if file.isDeleted { Tag(text: "Deleted") }
            }
            if file.isDeleted {
                Text("You deleted this from your Mac. The backup still has it.")
                    .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
        if file.canRestore {
            VStack(alignment: .leading, spacing: 4) {
                Text(file.versions.count == 1 ? "Version" : "Versions").font(.subheadline.weight(.medium)).foregroundStyle(.secondary)
                // ImageRenderer can't draw a ScrollView, so snapshots show the rows directly.
                if snapshot { versionRows } else { ScrollView { versionRows }.frame(maxHeight: 190) }
            }
        } else {
            Text("This file hasn't been backed up yet, so there's nothing to restore.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }

    @Environment(\.glazeSnapshotMode) private var snapshot

    private var versionRows: some View {
        VStack(spacing: 2) {
            ForEach(Array((model.selectedFile?.versions ?? []).enumerated()), id: \.element) { index, v in
                VersionRow(version: v, isLatest: index == 0, selected: v == model.chosenVersion) {
                    model.selectedVersion = v.uploadedAt
                }
            }
        }
    }

    private var destination: some View {
        VStack(alignment: .leading, spacing: 10) {
            Divider()
            VStack(alignment: .leading, spacing: 2) {
                Text("Restore to").font(.subheadline.weight(.medium)).foregroundStyle(.secondary)
                Label { Text(model.destinationDisplay).lineLimit(2).truncationMode(.middle) } icon: {
                    Image(systemName: "folder").foregroundStyle(.secondary)
                }
                .labelStyle(TightLabel())
            }
            if let o = model.outcome {
                Label { Text(o.text).font(.callout).fixedSize(horizontal: false, vertical: true).textSelection(.enabled) } icon: {
                    Image(systemName: o.isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                        .foregroundStyle(o.isError ? Color.orange : Color.green)
                }
                .labelStyle(TightLabel())
                if let url = o.restoredURL, !o.isError {
                    SetupButton(title: "Show in Finder", kind: .secondary) {
                        NSWorkspace.shared.activateFileViewerSelecting([url])
                    }
                }
            }
            HStack {
                SetupButton(title: "Change…", kind: .secondary) {
                    if let url = chooseFolder(model.destinationFolder) { model.destinationFolder = url }
                }
                Spacer()
                SetupButton(title: model.isRestoring ? "Restoring…" : "Restore", kind: .primary, enabled: model.canRestore) {
                    Task { await model.restoreSelected() }
                }
            }
        }
    }
}

struct VersionRow: View {
    let version: RestoreVersion
    let isLatest: Bool
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: selected ? "largecircle.fill.circle" : "circle")
                    .foregroundStyle(selected ? Color.accentColor : Color.secondary)
                VStack(alignment: .leading, spacing: 1) {
                    Text(Strings.dateTime(version.date)).foregroundStyle(.primary)
                    Text(isLatest ? "Latest · \(Strings.fileSize(version.size))" : Strings.fileSize(version.size))
                        .font(.caption).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8).padding(.vertical, 5)
            .background { if selected { RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color.accentColor.opacity(0.18)) } }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityLabel("\(Strings.dateTime(version.date)), \(isLatest ? "latest, " : "")\(Strings.fileSize(version.size))")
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

/// Snapshot-only stand-in for the window's title bar and toolbar (ImageRenderer can't draw them):
/// traffic lights, back, the folder name, the backup picker (several backups), search.
public struct RestoreToolbarLook: View {
    let title: String
    let canGoUp: Bool
    let backupName: String?
    let search: String
    public init(title: String, canGoUp: Bool, backupName: String?, search: String) {
        self.title = title; self.canGoUp = canGoUp; self.backupName = backupName; self.search = search
    }
    public var body: some View {
        HStack(spacing: 10) {
            HStack(spacing: 8) {
                ForEach([Color.red, .yellow, .green], id: \.self) { Circle().fill($0.opacity(0.85)).frame(width: 12, height: 12) }
            }
            Image(systemName: "chevron.left").opacity(canGoUp ? 1 : 0.3)
                .frame(width: 34, height: 28).glazeSurface(in: Capsule())
            Text(title).font(.headline)
            Spacer()
            if let backupName {
                HStack(spacing: 4) { Text(backupName); Image(systemName: "chevron.up.chevron.down").font(.caption2) }
                    .padding(.horizontal, 12).frame(height: 28).glazeSurface(in: Capsule())
            }
            Image(systemName: "arrow.clockwise").frame(width: 34, height: 28).glazeSurface(in: Capsule())
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                Text(search.isEmpty ? "Search by file name" : search)
                    .foregroundStyle(search.isEmpty ? Color.secondary : Color.primary)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10).frame(width: 200, height: 28).glazeSurface(in: Capsule())
        }
        .font(.body)
        .padding(.horizontal, 16).frame(height: 52)
    }
}
