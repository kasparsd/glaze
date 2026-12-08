import SwiftUI
import GlazeCore

public struct MenuView: View {
    @ObservedObject var store: StatusStore
    let actions: MenuActions

    public init(store: StatusStore, actions: MenuActions) {
        self.store = store
        self.actions = actions
    }

    private var backups: [BackupStatus] { store.report?.backups.filter(\.isRegistered) ?? [] }
    private var now: Date { store.now() }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            StatusHeader(state: store.overall, now: now)
                .padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 12)

            if !backups.isEmpty {
                Divider().padding(.horizontal, 16)
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(backups) { BackupRow(backup: $0, now: now) }
                }
                .padding(.horizontal, 16).padding(.vertical, 12)
            }

            if let hint = firstRunHint { hint.padding(.horizontal, 16).padding(.bottom, 12) }

            if let m = store.message {
                MessageLine(message: m).padding(.horizontal, 16).padding(.bottom, 10)
            }

            Divider().padding(.horizontal, 16)
            primaryButton.padding(.horizontal, 12).padding(.top, 12).padding(.bottom, 6)
            VStack(spacing: 0) {
                if store.overall == .needsFullDiskAccess {
                    MenuRow(title: "Back Up Now", symbol: "arrow.up.circle", enabled: store.canAct, action: actions.backUpNow)
                }
                if !store.isPaused {
                    MenuRow(title: "Pause Backups", symbol: "pause.circle", enabled: store.canAct, action: actions.togglePause)
                }
                MenuRow(title: "Restore a File…", symbol: "arrow.counterclockwise", action: actions.restoreFile)
                MenuRow(title: "Open Logs…", symbol: "doc.text.magnifyingglass", action: actions.openLogs)
                Divider().padding(.vertical, 4).padding(.horizontal, 4)
                MenuRow(title: "Quit Glaze", symbol: "power", shortcut: "⌘Q", key: "q", action: actions.quit)
            }
            .padding(.horizontal, 8).padding(.bottom, 8)
        }
        .frame(width: 330)
    }

    @ViewBuilder private var primaryButton: some View {
        if store.overall == .notSetUp {
            PrimaryButton(title: "Set Up Glaze…", symbol: "person.crop.circle.badge.plus", enabled: true, action: actions.openSetup)
        } else if store.overall == .daemonStopped {
            PrimaryButton(title: store.isWorking ? "Starting…" : "Start Glaze Backups", symbol: "play.fill",
                          enabled: store.canStartService, action: actions.startService)
        } else if store.overall == .needsFullDiskAccess {
            PrimaryButton(title: "Open Privacy Settings…", symbol: "lock.shield.fill", enabled: true, action: actions.openPrivacySettings)
        } else if store.isPaused {
            PrimaryButton(title: "Resume Backups", symbol: "play.fill", enabled: store.canAct, action: actions.togglePause)
        } else {
            PrimaryButton(title: store.isWorking ? "Working…" : "Back Up Now", symbol: "arrow.up.circle.fill",
                          enabled: store.canAct, action: actions.backUpNow)
        }
    }

    private var firstRunHint: AnyView? {
        guard store.overall == .needsFullDiskAccess else { return nil }
        return AnyView(Text(Strings.fullDiskAccessHint)
            .font(.callout).foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading))
    }
}

// MARK: - Pieces

struct StatusHeader: View {
    let state: OverallState
    let now: Date
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        HStack(spacing: 12) {
            badge
            VStack(alignment: .leading, spacing: 2) {
                Text(state.headline).font(.headline)
                Text(state.detail(now: now))
                    .font(.callout).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(state.headline). \(state.detail(now: now))")
    }

    /// The state glyph on a glass disc (macOS 26+) or a tinted material disc before that.
    /// Every state has its own symbol shape, so status never depends on colour alone.
    private var badge: some View {
        Group {
            if #available(macOS 26, *) {
                glyph.foregroundStyle(tone == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.white))
            } else {
                glyph.foregroundStyle(tone.map(AnyShapeStyle.init) ?? AnyShapeStyle(.secondary))
            }
        }
        .frame(width: 44, height: 44)
        .glazeSurface(in: Circle(), tint: tone)
        .accessibilityHidden(true)
    }

    private var glyph: some View {
        Image(systemName: state.symbolName)
            .font(.system(size: 20, weight: .semibold))
            .glazeActivityPulse(isWorking, reduceMotion: reduceMotion)
    }

    private var isWorking: Bool { if case .backingUp = state { return true } else { return false } }

    /// nil means a neutral (untinted) badge.
    private var tone: Color? {
        switch state {
        case .backedUp: return .green
        case .uploadedToBackblaze: return .blue
        case .needsFullDiskAccess, .needsAttention: return .orange
        case .backingUp: return .accentColor
        case .paused, .notSetUp, .daemonStopped: return nil
        }
    }
}

struct BackupRow: View {
    let backup: BackupStatus
    let now: Date

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Text(backup.name).font(.body.weight(.medium))
                if backup.isBackblaze {
                    Text("Backblaze")
                        .font(.caption.weight(.medium)).foregroundStyle(.secondary)
                        .padding(.horizontal, 7).padding(.vertical, 2)
                        .glazeSurface(in: Capsule())
                }
                Spacer(minLength: 0)
            }
            Text(detailLine).font(.callout).foregroundStyle(.secondary)
            ForEach(backup.problemTexts, id: \.self) { p in
                Label { Text(p).font(.callout) } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange).font(.caption)
                }
                .labelStyle(TightLabel())
            }
            if let note = backup.destinationNote {
                Label { Text(note).font(.callout) } icon: {
                    Image(systemName: "info.circle").foregroundStyle(.secondary).font(.caption)
                }
                .labelStyle(TightLabel())
                .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    private var detailLine: String {
        [backup.isBackblaze ? backup.lastBackupText(now: now).replacingOccurrences(of: "Backed up", with: "Uploaded") : backup.lastBackupText(now: now), backup.pendingText].compactMap { $0 }.joined(separator: " · ")
    }
}

struct TightLabel: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 5) {
            configuration.icon
            configuration.title.fixedSize(horizontal: false, vertical: true)
        }
    }
}

struct MessageLine: View {
    let message: StatusStore.Message
    var body: some View {
        Label {
            Text(message.text).font(.callout).lineLimit(3)
        } icon: {
            Image(systemName: message.isError ? "xmark.octagon.fill" : "checkmark.circle")
                .foregroundStyle(message.isError ? Color.red : Color.green)
        }
        .labelStyle(TightLabel())
    }
}

struct HintBox: View {
    let title: String
    let text: String
    let command: String
    let copy: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.callout.weight(.semibold))
            Text(text).font(.callout).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Text(command).font(.system(.callout, design: .monospaced)).textSelection(.enabled)
                Spacer(minLength: 0)
                if let copy {
                    Button(action: copy) { Image(systemName: "doc.on.doc") }
                        .buttonStyle(.plain).help("Copy command").accessibilityLabel("Copy command")
                }
            }
            .padding(.horizontal, 8).padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(.quaternary))
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(.quinary))
    }
}

/// The one prominent action: a system glass-prominent button on macOS 26+, bordered-prominent before.
struct PrimaryButton: View {
    let title: String
    let symbol: String
    var enabled = true
    let action: () -> Void
    @Environment(\.glazeSnapshotMode) private var snapshot

    var body: some View {
        if snapshot {
            DrawnButtonLook(prominent: true, enabled: enabled) { Label(title, systemImage: symbol).frame(maxWidth: .infinity) }
        } else {
            Button(action: action) {
                Label(title, systemImage: symbol)
                    .frame(maxWidth: .infinity)
            }
            .glazeButton(prominent: true)
            .controlSize(.large)
            .disabled(!enabled)
        }
    }
}

/// A native-feeling menu row: icon, title, accent highlight under the pointer or keyboard focus.
struct MenuRow: View {
    let title: String
    let symbol: String
    var shortcut: String? = nil
    var key: KeyEquivalent? = nil
    var enabled = true
    let action: () -> Void
    @State private var hovering = false
    @FocusState private var focused: Bool

    private var highlighted: Bool { (hovering || focused) && enabled }

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: symbol).frame(width: 18)
                    .foregroundStyle(highlighted ? AnyShapeStyle(.white) : AnyShapeStyle(.secondary))
                Text(title)
                Spacer(minLength: 0)
                if let shortcut {
                    Text(shortcut).foregroundStyle(highlighted ? AnyShapeStyle(.white.opacity(0.8)) : AnyShapeStyle(.secondary))
                }
            }
            .font(.body)
            .foregroundStyle(highlighted ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
            .padding(.horizontal, 10).padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(highlighted ? Color.accentColor : Color.clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusable(enabled)
        .focused($focused)
        .modifier(OptionalShortcut(key: key))
        .disabled(!enabled)
        .onHover { hovering = $0 }
    }
}

private struct OptionalShortcut: ViewModifier {
    let key: KeyEquivalent?
    func body(content: Content) -> some View {
        if let key { content.keyboardShortcut(key, modifiers: .command) } else { content }
    }
}
