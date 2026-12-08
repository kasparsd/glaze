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
                Divider().padding(.horizontal, 12)
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(backups) { BackupRow(backup: $0, now: now) }
                }
                .padding(.horizontal, 16).padding(.vertical, 12)
            }

            if let hint = firstRunHint { hint.padding(.horizontal, 16).padding(.bottom, 12) }

            if let m = store.message {
                MessageLine(message: m).padding(.horizontal, 16).padding(.bottom, 10)
            }

            Divider().padding(.horizontal, 12)
            VStack(spacing: 2) {
                primaryButton.padding(.bottom, 4)
                if store.overall == .needsFullDiskAccess {
                    MenuRow(title: "Back Up Now", symbol: "arrow.up.circle", enabled: store.canAct, action: actions.backUpNow)
                }
                if !store.isPaused {
                    MenuRow(title: "Pause Backups", symbol: "pause.circle", enabled: store.canAct, action: actions.togglePause)
                }
                MenuRow(title: "Restore a File…", symbol: "arrow.counterclockwise", action: actions.restoreFile)
                MenuRow(title: "Open Logs…", symbol: "doc.text.magnifyingglass", action: actions.openLogs)
                Divider().padding(.vertical, 4)
                MenuRow(title: "Quit Glaze", symbol: "power", shortcut: "⌘Q", action: actions.quit)
            }
            .padding(8)
        }
        .frame(width: 330)
    }

    @ViewBuilder private var primaryButton: some View {
        if store.overall == .needsFullDiskAccess {
            PrimaryButton(title: "Open Privacy Settings…", symbol: "lock.shield.fill", enabled: true, action: actions.openPrivacySettings)
        } else if store.isPaused {
            PrimaryButton(title: "Resume Backups", symbol: "play.fill", enabled: store.canAct, action: actions.togglePause)
        } else {
            PrimaryButton(title: store.isWorking ? "Working…" : "Back Up Now", symbol: "arrow.up.circle.fill",
                          enabled: store.canAct, action: actions.backUpNow)
        }
    }

    private var firstRunHint: AnyView? {
        switch store.overall {
        case .notSetUp:
            return AnyView(HintBox(title: "Set up your first backup",
                                   text: "Open Terminal and run this command, then follow the steps:",
                                   command: Strings.signinCommand, copy: actions.copySigninCommand))
        case .needsFullDiskAccess:
            return AnyView(Text(Strings.fullDiskAccessHint)
                .font(.system(size: 11.5)).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading))
        case .daemonStopped:
            return AnyView(HintBox(title: "Start the background service",
                                   text: "Open Terminal and run:",
                                   command: Strings.serviceCommand, copy: nil))
        default:
            return nil
        }
    }
}

// MARK: - Pieces

struct StatusHeader: View {
    let state: OverallState
    let now: Date

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: state.symbolName)
                .font(.system(size: 30))
                .foregroundStyle(tone)
                .frame(width: 34)
            VStack(alignment: .leading, spacing: 2) {
                Text(state.headline).font(.system(size: 14, weight: .semibold))
                Text(state.detail(now: now))
                    .font(.system(size: 12)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(state.headline). \(state.detail(now: now))")
    }

    private var tone: Color {
        switch state {
        case .backedUp: return .green
        case .uploadedToBackblaze: return .blue
        case .needsFullDiskAccess: return .orange
        case .backingUp: return .accentColor
        case .needsAttention: return .orange
        case .paused, .notSetUp, .daemonStopped: return .secondary
        }
    }
}

struct BackupRow: View {
    let backup: BackupStatus
    let now: Date

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Text(backup.name).font(.system(size: 13, weight: .medium))
                if backup.isBackblaze {
                    Text("Backblaze")
                        .font(.system(size: 10, weight: .medium)).foregroundStyle(.secondary)
                        .padding(.horizontal, 5).padding(.vertical, 1)
                        .background(Capsule().fill(Color.primary.opacity(0.08)))
                }
                Spacer(minLength: 0)
            }
            Text(detailLine).font(.system(size: 11.5)).foregroundStyle(.secondary)
            ForEach(backup.problemTexts, id: \.self) { p in
                Label { Text(p).font(.system(size: 11.5)) } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange).font(.system(size: 10))
                }
                .labelStyle(TightLabel())
            }
            if let note = backup.destinationNote {
                Label { Text(note).font(.system(size: 11.5)) } icon: {
                    Image(systemName: "info.circle").foregroundStyle(.secondary).font(.system(size: 10))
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
            Text(message.text).font(.system(size: 11.5)).lineLimit(3)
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
            Text(title).font(.system(size: 12.5, weight: .semibold))
            Text(text).font(.system(size: 11.5)).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Text(command).font(.system(size: 12, design: .monospaced)).textSelection(.enabled)
                Spacer(minLength: 0)
                if let copy {
                    Button(action: copy) {
                        Image(systemName: "doc.on.doc").font(.system(size: 11))
                    }
                    .buttonStyle(.plain).help("Copy command")
                }
            }
            .padding(.horizontal, 8).padding(.vertical, 6)
            .background(RoundedRectangle(cornerRadius: 5).fill(Color.primary.opacity(0.07)))
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(Color.primary.opacity(0.05)))
    }
}

struct PrimaryButton: View {
    let title: String
    let symbol: String
    var enabled = true
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Image(systemName: symbol)
                Text(title).fontWeight(.medium)
            }
            .font(.system(size: 13))
            .foregroundStyle(.white)
            .frame(maxWidth: .infinity).padding(.vertical, 7)
            .background(RoundedRectangle(cornerRadius: 7).fill(Color.accentColor))
            .opacity(enabled ? 1 : 0.4)
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
    }
}

/// A native-feeling menu row: icon, title, highlight under the pointer.
struct MenuRow: View {
    let title: String
    let symbol: String
    var shortcut: String? = nil
    var enabled = true
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: symbol).frame(width: 18)
                    .foregroundStyle(hovering && enabled ? Color.white : Color.secondary)
                Text(title)
                Spacer(minLength: 0)
                if let shortcut { Text(shortcut).foregroundStyle(hovering && enabled ? Color.white.opacity(0.8) : Color.secondary) }
            }
            .font(.system(size: 13))
            .foregroundStyle(hovering && enabled ? Color.white : Color.primary)
            .padding(.horizontal, 8).padding(.vertical, 5)
            .background(RoundedRectangle(cornerRadius: 5).fill(hovering && enabled ? Color.accentColor : Color.clear))
            .contentShape(Rectangle())
            .opacity(enabled ? 1 : 0.4)
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .onHover { hovering = $0 }
    }
}
