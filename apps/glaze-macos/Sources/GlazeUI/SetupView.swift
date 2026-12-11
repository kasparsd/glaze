import SwiftUI
import AppKit
import GlazeCore

public enum FolderPicker {
    /// Directories only, several at once.
    @MainActor public static func choose() -> [String] {
        NSApp.activate(ignoringOtherApps: true)
        let p = NSOpenPanel()
        p.title = "Choose Folders to Back Up"
        p.prompt = "Add"
        p.canChooseFiles = false
        p.canChooseDirectories = true
        p.allowsMultipleSelection = true
        return p.runModal() == .OK ? p.urls.map(\.path) : []
    }
}

/// One step per screen.
public struct SetupView: View {
    @ObservedObject var setup: SetupCoordinator
    let onClose: () -> Void
    let pickFolders: @MainActor () -> [String]
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(setup: SetupCoordinator, onClose: @escaping () -> Void = {},
                pickFolders: @escaping @MainActor () -> [String] = FolderPicker.choose) {
        self.setup = setup; self.onClose = onClose; self.pickFolders = pickFolders
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            content.padding(.top, 8)
            if let e = setup.errorMessage {
                Label { Text(e).font(.callout).fixedSize(horizontal: false, vertical: true) } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                }
                .padding(.top, 10)
            }
            footer.padding(.top, 16)
        }
        .padding(24)
        // Width is fixed; height follows the step's content (the window is `.contentSize`).
        .frame(width: 520, alignment: .topLeading)
        .fixedSize(horizontal: false, vertical: true)
        .animation(reduceMotion ? nil : .default, value: setup.step)
    }

    // MARK: Header

    private var info: (symbol: String, title: String, subtitle: String) {
        switch setup.step {
        case .destination:
            if setup.purpose == .addBackup {
                return ("plus.circle.fill", "Add a backup", "Name it and choose where Glaze should keep it. Your other backups carry on as they are.")
            }
            return ("externaldrive.badge.icloud", "Set up Glaze", "Where should Glaze keep your backups?")
        case .email: return ("person.crop.circle", "Sign in", "Enter the email address of your account.")
        case .challenge(let t):
            return t == "password" ? ("lock.fill", "Your password", "Enter the password for your account.")
                                   : ("number.circle.fill", "Verification code", Strings.challengePrompt(t))
        case .recoveryKey:
            if case .recoveryKey = setup.purpose { return ("key.fill", "Your new recovery key", Strings.newRecoveryKeyExplanation) }
            return ("key.fill", "Your recovery key", Strings.recoveryKeyExplanation)
        case .newKeyIntro:
            return ("key.fill", Strings.newRecoveryKeyTitle,
                    setup.registration?.recovery == "not_set_up" ? Strings.newRecoveryKeyDetailFirst : Strings.newRecoveryKeyDetail)
        case .folders:
            if case .editFolders = setup.purpose {
                return ("folder.fill", "Choose folders", setup.isBackblaze
                        ? "Glaze uploads these folders. Changes apply to the next upload."
                        : "Glaze backs up these folders. Changes apply to your next backup.")
            }
            if setup.purpose == .addBackup {
                return ("folder.fill", "What should go in “\(setup.displayName)”?", "A folder can be in more than one backup, so you have a second copy somewhere else.")
            }
            if case .finishSetup = setup.purpose {
                return ("folder.fill", "What should Glaze back up?", "Your backup is registered, but no folders are chosen yet. Your whole home folder is a good start.")
            }
            return ("folder.fill", "What should Glaze back up?", "Choose the folders to protect. Your whole home folder is a good start.")
        case .finishing: return ("arrow.triangle.2.circlepath", "Almost there", "Getting everything ready.")
        case .done:
            switch setup.purpose {
            case .editFolders: return ("checkmark.circle.fill", "Folders updated", setup.isBackblaze
                                       ? "Glaze will upload the new folders in the background."
                                       : "Glaze will back up the new folders in the background.")
            case .recoveryKey: return ("checkmark.circle.fill", "Recovery key saved", "Your previous recovery key no longer works. Keep this one somewhere safe.")
            case .setup, .finishSetup, .addBackup:
                return (setup.isBackblaze ? "info.circle.fill" : "checkmark.circle.fill",
                        Strings.setupDoneTitle(backblaze: setup.isBackblaze), Strings.setupDoneDetail(backblaze: setup.isBackblaze))
            }
        }
    }

    private var header: some View {
        let i = info
        return HStack(alignment: .top, spacing: 14) {
            if isWelcome { appIcon } else { stepIcon(i.symbol) }
            VStack(alignment: .leading, spacing: 4) {
                Text(i.title).font(.title2.weight(.semibold)).accessibilityAddTraits(.isHeader)
                Text(i.subtitle).font(.body).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .accessibilityElement(children: .contain)
    }

    /// The first screen of a first-time setup introduces the app.
    private var isWelcome: Bool { setup.step == .destination && setup.purpose == .setup }

    /// The system's own copy of the app icon, so it follows the person's icon appearance
    /// (HIG: App icons).
    private var appIcon: some View {
        Image(nsImage: NSApplication.shared.applicationIconImage)
            .resizable()
            .frame(width: 56, height: 56)
            .accessibilityHidden(true)
    }

    /// The step's SF Symbol, tinted; green on completion (info-blue for a Backblaze upload: "uploading" isn't "protected").
    private func stepIcon(_ symbol: String) -> some View {
        let tint: Color = setup.step == .done ? (setup.isBackblaze ? .blue : .green) : .accentColor
        return Image(systemName: symbol)
            .font(.largeTitle)
            .symbolRenderingMode(.hierarchical)
            .foregroundStyle(tint)
            .frame(width: 40)
            .glazeSymbolReplace(reduceMotion: reduceMotion)
            .accessibilityHidden(true)
    }

    // MARK: Content

    @ViewBuilder private var content: some View {
        switch setup.step {
        case .destination: destinationContent
        case .email:
            form {
                Section {
                    TextField("Email", text: $setup.email, prompt: Text("name@example.com"))
                        .disableAutocorrection(true).onSubmit(setup.submitEmail)
                    if setup.isBusy { BusyLine(text: "Signing in…") }
                }
            }
        case .challenge(let t):
            form {
                Section {
                    if t == "password" {
                        SecureField("Password", text: $setup.answer).onSubmit(setup.submitAnswer)
                    } else {
                        TextField("Code", text: $setup.answer).disableAutocorrection(true).onSubmit(setup.submitAnswer)
                    }
                    if setup.isBusy { BusyLine(text: "Checking…") }
                }
            }
        case .folders: foldersContent
        case .recoveryKey: recoveryContent
        case .newKeyIntro:
            if setup.isBusy { BusyLine(text: "Creating your new recovery key…") }
        case .finishing:
            if setup.errorMessage == nil { BusyLine(text: setup.finishStatus.isEmpty ? "Working…" : setup.finishStatus) }
        case .done: DoneSummary(setup: setup)
        }
    }

    /// A grouped `Form` that is as tall as its rows, so the window can follow the content.
    private func form<C: View>(@ViewBuilder _ content: () -> C) -> some View {
        Form(content: content)
            .formStyle(.grouped)
            .scrollDisabled(true)
            .scrollContentBackground(.hidden)
    }

    private var destinationContent: some View {
        form {
            if setup.purpose == .addBackup {
                Section {
                    TextField("Name", text: $setup.displayName, prompt: Text("Photos offsite"))
                        .onSubmit(setup.continueFromDestination)
                    if setup.isNameTaken {
                        Label("Another backup already has this name.", systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.secondary)
                    }
                }
            }
            Section {
                Picker("Where should Glaze keep your backups?", selection: $setup.choice) {
                    Text(Strings.glazeChoiceTitle).tag(SetupCoordinator.DestinationChoice.glazeServer)
                    Text(Strings.backblazeChoiceTitle).tag(SetupCoordinator.DestinationChoice.backblaze)
                }
                .pickerStyle(.radioGroup).labelsHidden()
                if setup.choice == .glazeServer {
                    TextField("Server address", text: $setup.serverURL, prompt: Text("https://backup.example.com"))
                        .disableAutocorrection(true).onSubmit(setup.continueFromDestination)
                }
            }
        }
    }

    private var foldersContent: some View {
        form {
            Section("Folders") {
                ForEach(setup.folders, id: \.self) { path in
                    LabeledContent {
                        Button("Remove", role: .destructive) { setup.removeFolder(path) }
                            .buttonStyle(.borderless).accessibilityLabel("Remove \(path)")
                    } label: {
                        Label {
                            VStack(alignment: .leading, spacing: 1) {
                                Text((path as NSString).abbreviatingWithTildeInPath).lineLimit(1).truncationMode(.middle)
                                if let also = BackupStatus.overlap(of: path, in: setup.existingBackups) {
                                    Text(also).font(.caption).foregroundStyle(.secondary)
                                }
                            }
                        } icon: { Image(systemName: "folder.fill").foregroundStyle(Color.accentColor) }
                    }
                }
                if setup.folders.isEmpty { Text("No folders chosen").foregroundStyle(.secondary) }
                HStack {
                    Button("Add Folder…") { setup.addFolders(pickFolders()) }
                    if !setup.existingBackups.isEmpty {
                        Menu("Same Folders As") {
                            ForEach(setup.existingBackups) { b in
                                Button(b.displayName) { setup.addFolders(from: b) }
                            }
                        }
                        .fixedSize()
                    }
                }
            }
        }
    }

    private var recoveryContent: some View {
        VStack(alignment: .leading, spacing: 14) {
            RecoveryKeyBox(key: setup.recoveryKey ?? "", backup: setup.backupInUse, server: setup.serverDisplayName)
            if let w = setup.recoveryWarning {
                Label { Text(w).font(.callout).fixedSize(horizontal: false, vertical: true) } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            Toggle("I've saved my recovery key", isOn: $setup.recoveryConfirmed).toggleStyle(.checkbox)
        }
        .padding(.top, 8)
    }

    // MARK: Footer

    /// Standard positions: Back or Cancel on the left, the primary (default) action on the right.
    @ViewBuilder private var footer: some View {
        HStack {
            switch setup.step {
            case .destination:
                if setup.purpose == .addBackup { SetupButton(title: "Cancel", kind: .cancel, action: onClose) }
                Spacer()
                SetupButton(title: "Continue", kind: .primary, enabled: setup.canContinueDestination, action: setup.continueFromDestination)
            case .email:
                SetupButton(title: "Back", kind: .secondary, enabled: !setup.isBusy, action: setup.back)
                Spacer()
                SetupButton(title: "Continue", kind: .primary, enabled: setup.canSubmitEmail, action: setup.submitEmail)
            case .challenge:
                SetupButton(title: "Back", kind: .secondary, action: setup.back)
                Spacer()
                SetupButton(title: "Continue", kind: .primary, enabled: setup.canSubmitAnswer, action: setup.submitAnswer)
            case .folders:
                if case .editFolders = setup.purpose { SetupButton(title: "Cancel", kind: .cancel, action: onClose) }
                Spacer()
                SetupButton(title: { if case .editFolders = setup.purpose { return "Save" } else { return "Continue" } }(),
                            kind: .primary, enabled: !setup.folders.isEmpty, action: setup.continueFromFolders)
            case .recoveryKey:
                Spacer()
                SetupButton(title: "Continue", kind: .primary, enabled: setup.canContinueRecovery) { setup.continueFromRecoveryKey() }
            case .newKeyIntro:
                SetupButton(title: "Cancel", kind: .cancel, enabled: !setup.isBusy, action: onClose)
                Spacer()
                SetupButton(title: "Create New Key", kind: .primary, enabled: !setup.isBusy, action: setup.createNewRecoveryKey)
            case .finishing:
                Spacer()
                if setup.errorMessage != nil {
                    SetupButton(title: "Try Again", kind: .primary, action: setup.retryFinish)
                }
            case .done:
                Spacer()
                SetupButton(title: "Done", kind: .primary, action: onClose)
            }
        }
    }
}

// MARK: - Pieces

struct BusyLine: View {
    let text: String
    var body: some View {
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text(text).foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
    }
}

/// A standard bordered button: prominent (and the Return key) for the primary action, Escape for cancel.
/// The system draws it as glass on macOS 26.
struct SetupButton: View {
    enum Kind { case primary, secondary, cancel }
    let title: String
    let kind: Kind
    var enabled = true
    let action: () -> Void
    @Environment(\.glazeLegacyStyle) private var legacy

    var body: some View {
        switch kind {
        case .primary:
            Button(title, action: action).buttonStyle(.borderedProminent).glazeButtonShape(legacy: legacy)
                .controlSize(.large).keyboardShortcut(.defaultAction).disabled(!enabled)
        case .cancel:
            Button(title, action: action).buttonStyle(.bordered).glazeButtonShape(legacy: legacy)
                .controlSize(.large).keyboardShortcut(.cancelAction).disabled(!enabled)
        case .secondary:
            Button(title, action: action).buttonStyle(.bordered).glazeButtonShape(legacy: legacy)
                .controlSize(.large).disabled(!enabled)
        }
    }
}

struct RecoveryKeyBox: View {
    let key: String
    var backup: String? = nil
    var server: String? = nil
    @State private var copied = false
    @State private var saved = false

    var body: some View {
        VStack(spacing: 12) {
            GroupBox {
                VStack(spacing: 6) {
                    ForEach(Array(Strings.recoveryKeyRows(key).enumerated()), id: \.offset) { _, row in
                        HStack(spacing: 14) {
                            ForEach(Array(row.enumerated()), id: \.offset) { _, g in
                                Text(g).font(.system(.title2, design: .monospaced).weight(.semibold))
                            }
                        }
                    }
                }
                .textSelection(.enabled)
                .frame(maxWidth: .infinity).padding(.vertical, 8)
            }
            .accessibilityLabel("Recovery key: \(key.replacingOccurrences(of: "-", with: " "))")
            HStack(spacing: 10) {
                SetupButton(title: copied ? "Copied" : "Copy", kind: .secondary) {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(key, forType: .string)
                    copied = true
                }
                // Writes a file only where the user chooses to put it.
                SetupButton(title: saved ? "Saved" : "Save as Text…", kind: .secondary) {
                    saved = RecoveryKeyExport.saveAsText(key: key, backup: backup, server: server) || saved
                }
            }
        }
    }
}

enum RecoveryKeyExport {
    /// A save panel, then the key as a small text file at the chosen path. Never writes anywhere unasked.
    @MainActor static func saveAsText(key: String, backup: String?, server: String?) -> Bool {
        NSApp.activate(ignoringOtherApps: true)
        let panel = NSSavePanel()
        panel.title = "Save Recovery Key"
        panel.message = "Keep this file somewhere safe, away from this Mac's backups, like a password manager."
        panel.nameFieldStringValue = "Glaze recovery key.txt"
        panel.directoryURL = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let url = panel.url else { return false }
        let text = Strings.recoveryKeyFileContents(key: key, backup: backup, server: server)
        do {
            try text.write(to: url, atomically: true, encoding: .utf8)
            try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
            return true
        } catch {
            let a = NSAlert(error: error)
            a.runModal()
            return false
        }
    }
}

/// What was set up, on the last screen.
struct DoneSummary: View {
    @ObservedObject var setup: SetupCoordinator

    var body: some View {
        Form {
            Section {
                ForEach(Array(summaryRows.enumerated()), id: \.offset) { _, row in
                    LabeledContent {
                        if let d = row.detail { Text(d).multilineTextAlignment(.trailing) }
                    } label: {
                        Label { Text(row.title) } icon: { Image(systemName: row.symbol).foregroundStyle(row.tint) }
                    }
                }
            }
        }
        .formStyle(.grouped)
        .scrollDisabled(true)
        .scrollContentBackground(.hidden)
    }

    struct Row { var symbol: String; var tint: Color; var title: String; var detail: String? }

    var summaryRows: [Row] {
        var rows: [Row] = []
        if !setup.savedFolders.isEmpty {
            let shown = setup.savedFolders.prefix(3).map { Strings.folderDisplay($0) }
            let more = setup.savedFolders.count - shown.count
            rows.append(Row(symbol: "folder.fill", tint: .accentColor,
                            title: setup.isBackblaze ? "Uploading" : "Backing up",
                            detail: shown.joined(separator: "\n") + (more > 0 ? "\n+ \(more) more" : "")))
        }
        if let server = setup.serverDisplayName {
            rows.append(Row(symbol: "externaldrive.fill", tint: .secondary, title: setup.isBackblaze ? "Destination" : "Server", detail: server))
        }
        if setup.recoveryKeySaved {
            rows.append(Row(symbol: "checkmark.circle.fill", tint: .green, title: "Recovery key saved ✓", detail: nil))
        }
        rows.append(Row(symbol: "menubar.rectangle", tint: .secondary, title: "In the menu bar", detail: Strings.menuBarHint))
        return rows
    }
}
