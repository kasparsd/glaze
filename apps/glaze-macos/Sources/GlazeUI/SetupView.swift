import SwiftUI
import AppKit
import GlazeCore

private struct SnapshotModeKey: EnvironmentKey { static let defaultValue = false }

public extension EnvironmentValues {
    /// ImageRenderer can't draw AppKit-backed controls (text fields, checkboxes, bordered buttons),
    /// so snapshots swap in drawn look-alikes. The app itself never sets this.
    var glazeSnapshotMode: Bool {
        get { self[SnapshotModeKey.self] }
        set { self[SnapshotModeKey.self] = newValue }
    }
}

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
            content.padding(.top, 18)
            Spacer(minLength: 12)
            if let e = setup.errorMessage {
                Label { Text(e).font(.callout).fixedSize(horizontal: false, vertical: true) } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                }
                .labelStyle(TightLabel())
                .padding(.bottom, 10)
            }
            footer
        }
        .padding(28)
        .frame(width: 500, height: 440, alignment: .topLeading)
        .animation(reduceMotion ? nil : .default, value: setup.step)
    }

    // MARK: Header

    private var info: (symbol: String, title: String, subtitle: String) {
        switch setup.step {
        case .destination: return ("externaldrive.badge.icloud", "Set up Glaze", "Where should Glaze keep your backups?")
        case .email: return ("person.crop.circle", "Sign in", "Enter the email address of your account.")
        case .challenge(let t):
            return t == "password" ? ("lock.fill", "Your password", "Enter the password for your account.")
                                   : ("number.circle.fill", "Verification code", Strings.challengePrompt(t))
        case .folders: return ("folder.fill", "What should Glaze back up?", "Choose the folders to protect. Your whole home folder is a good start.")
        case .recoveryKey: return ("key.fill", "Your recovery key", Strings.recoveryKeyExplanation)
        case .finishing: return ("arrow.triangle.2.circlepath", "Almost there", "Getting everything ready.")
        case .done: return ("checkmark.circle.fill", Strings.setupDoneTitle, Strings.setupDoneDetail(backblaze: setup.isBackblaze))
        }
    }

    private var header: some View {
        let i = info
        return HStack(alignment: .top, spacing: 14) {
            stepBadge(i.symbol)
            VStack(alignment: .leading, spacing: 4) {
                Text(i.title).font(.title2.weight(.semibold)).accessibilityAddTraits(.isHeader)
                Text(i.subtitle).font(.body).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .accessibilityElement(children: .contain)
    }

    /// Step glyph on a glass disc (macOS 26+); green on completion.
    private func stepBadge(_ symbol: String) -> some View {
        let done = setup.step == .done
        return Group {
            if #available(macOS 26, *) {
                Image(systemName: symbol).foregroundStyle(.white)
            } else {
                Image(systemName: symbol).foregroundStyle(done ? Color.green : Color.accentColor)
            }
        }
        .font(.system(size: 22, weight: .semibold))
        .frame(width: 48, height: 48)
        .glazeSurface(in: Circle(), tint: done ? .green : .accentColor)
        .glazeSymbolReplace(reduceMotion: reduceMotion)
        .accessibilityHidden(true)
    }

    // MARK: Content

    @ViewBuilder private var content: some View {
        switch setup.step {
        case .destination: destinationContent
        case .email:
            VStack(alignment: .leading, spacing: 8) {
                SetupField(title: "Email", text: $setup.email, secure: false, onSubmit: setup.submitEmail)
                if setup.isBusy { BusyLine(text: "Signing in…") }
            }
        case .challenge(let t):
            VStack(alignment: .leading, spacing: 8) {
                SetupField(title: t == "password" ? "Password" : "Code", text: $setup.answer,
                           secure: t == "password", onSubmit: setup.submitAnswer)
                if setup.isBusy { BusyLine(text: "Checking…") }
            }
        case .folders: foldersContent
        case .recoveryKey: recoveryContent
        case .finishing:
            if setup.errorMessage == nil { BusyLine(text: setup.finishStatus.isEmpty ? "Working…" : setup.finishStatus) }
        case .done: EmptyView()
        }
    }

    private var destinationContent: some View {
        VStack(alignment: .leading, spacing: 14) {
            ChoiceRow(title: Strings.glazeChoiceTitle, selected: setup.choice == .glazeServer) { setup.choice = .glazeServer }
            if setup.choice == .glazeServer {
                SetupField(title: "https://backup.example.com", text: $setup.serverURL, secure: false,
                           onSubmit: setup.continueFromDestination)
                    .padding(.leading, 26)
            }
            ChoiceRow(title: Strings.backblazeChoiceTitle, selected: setup.choice == .backblaze) { setup.choice = .backblaze }
        }
    }

    private var foldersContent: some View {
        VStack(alignment: .leading, spacing: 8) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(setup.folders.enumerated()), id: \.element) { idx, path in
                    HStack(spacing: 8) {
                        Image(systemName: "folder.fill").foregroundStyle(Color.accentColor)
                        Text((path as NSString).abbreviatingWithTildeInPath)
                            .font(.body).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: 0)
                        Button { setup.removeFolder(path) } label: { Image(systemName: "minus.circle.fill") }
                            .buttonStyle(.plain).foregroundStyle(.secondary)
                            .help("Remove").accessibilityLabel("Remove \(path)")
                    }
                    .padding(.horizontal, 10).padding(.vertical, 7)
                    if idx < setup.folders.count - 1 { Divider() }
                }
                if setup.folders.isEmpty {
                    Text("No folders chosen").foregroundStyle(.secondary).padding(10)
                }
            }
            .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(.quinary))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(.separator))
            SetupButton(title: "Add Folder…", kind: .secondary) { setup.addFolders(pickFolders()) }
        }
    }

    private var recoveryContent: some View {
        VStack(alignment: .leading, spacing: 14) {
            RecoveryKeyBox(key: setup.recoveryKey ?? "")
            SetupCheckbox(title: "I've saved my recovery key", isOn: $setup.recoveryConfirmed)
        }
    }

    // MARK: Footer

    @ViewBuilder private var footer: some View {
        HStack {
            switch setup.step {
            case .destination:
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
                Spacer()
                SetupButton(title: "Continue", kind: .primary, enabled: !setup.folders.isEmpty, action: setup.continueFromFolders)
            case .recoveryKey:
                Spacer()
                SetupButton(title: "Continue", kind: .primary, enabled: setup.canContinueRecovery) { setup.continueFromRecoveryKey() }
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
    @Environment(\.glazeSnapshotMode) private var snapshot
    var body: some View {
        HStack(spacing: 8) {
            if snapshot { Image(systemName: "arrow.triangle.2.circlepath").foregroundStyle(.secondary) }
            else { ProgressView().controlSize(.small) }
            Text(text).font(.body).foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
    }
}

struct ChoiceRow: View {
    let title: String
    let selected: Bool
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(selected ? Color.accentColor : Color.secondary)
                Text(title).font(.body).foregroundStyle(.primary)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 14).padding(.vertical, 12)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .glazeSurface(in: RoundedRectangle(cornerRadius: 16, style: .continuous),
                      tint: selected ? Color.accentColor.opacity(0.22) : nil, interactive: true)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

struct SetupField: View {
    let title: String
    @Binding var text: String
    let secure: Bool
    var onSubmit: () -> Void = {}
    @Environment(\.glazeSnapshotMode) private var snapshot

    var body: some View {
        if snapshot {
            Text(text.isEmpty ? title : (secure ? String(repeating: "•", count: text.count) : text))
                .font(.body).foregroundStyle(text.isEmpty ? Color.secondary : Color.primary)
                .padding(.horizontal, 8).padding(.vertical, 6)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 6).fill(Color.white))
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.primary.opacity(0.25)))
        } else if secure {
            SecureField(title, text: $text).textFieldStyle(.roundedBorder).controlSize(.large).onSubmit(onSubmit)
        } else {
            TextField(title, text: $text).textFieldStyle(.roundedBorder).controlSize(.large)
                .disableAutocorrection(true).onSubmit(onSubmit)
        }
    }
}

struct SetupCheckbox: View {
    let title: String
    @Binding var isOn: Bool
    @Environment(\.glazeSnapshotMode) private var snapshot
    var body: some View {
        if snapshot {
            HStack(spacing: 6) {
                Image(systemName: isOn ? "checkmark.square.fill" : "square")
                    .foregroundStyle(isOn ? Color.accentColor : Color.secondary)
                Text(title)
            }.font(.body)
        } else {
            Toggle(title, isOn: $isOn).toggleStyle(.checkbox)
        }
    }
}

struct SetupButton: View {
    enum Kind { case primary, secondary }
    let title: String
    let kind: Kind
    var enabled = true
    let action: () -> Void
    @Environment(\.glazeSnapshotMode) private var snapshot

    var body: some View {
        if snapshot {
            DrawnButtonLook(prominent: kind == .primary, enabled: enabled) { Text(title) }
        } else if kind == .primary {
            Button(title, action: action).glazeButton(prominent: true).controlSize(.large)
                .keyboardShortcut(.defaultAction).disabled(!enabled)
        } else {
            Button(title, action: action).glazeButton(prominent: false).controlSize(.large)
                .disabled(!enabled)
        }
    }
}

struct RecoveryKeyBox: View {
    let key: String
    @State private var copied = false
    @Environment(\.glazeSnapshotMode) private var snapshot

    var body: some View {
        VStack(spacing: 12) {
            VStack(spacing: 6) {
                ForEach(Array(Strings.recoveryKeyRows(key).enumerated()), id: \.offset) { _, row in
                    HStack(spacing: 14) {
                        ForEach(Array(row.enumerated()), id: \.offset) { _, g in
                            Text(g).font(.system(.title, design: .monospaced).weight(.semibold))
                        }
                    }
                }
            }
            .textSelection(.enabled)
            .frame(maxWidth: .infinity).padding(.vertical, 16)
            .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(.quinary))
            .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(.separator))
            .accessibilityLabel("Recovery key: \(key.replacingOccurrences(of: "-", with: " "))")
            SetupButton(title: copied ? "Copied" : "Copy", kind: .secondary) {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(key, forType: .string)
                copied = true
            }
        }
    }
}
