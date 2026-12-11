import SwiftUI
import AppKit
import GlazeCore

/// The menu bar panel. It is a `MenuBarExtra` in `.window` style, so the system draws the panel (glass on
/// macOS 26); the content is standard controls only: `Button` (borderedProminent for the one primary action,
/// borderless for rows), `Toggle` for Pause, `Label`, `ProgressView` and `Divider`.
public struct MenuView: View {
    @ObservedObject var store: StatusStore
    let actions: MenuActions
    /// The snapshot tool renders without the window probe (there is no menu bar panel to watch).
    var observesWindow = true

    public init(store: StatusStore, actions: MenuActions, observesWindow: Bool = true) {
        self.store = store
        self.actions = actions
        self.observesWindow = observesWindow
    }

    private var backups: [BackupStatus] { store.registeredBackups }
    /// With more than one, each row says where it goes and managing them moves to Settings.
    private var several: Bool { backups.count > 1 }
    private var now: Date { store.now() }
    private var working: Bool { store.report?.daemon?.isWorking == true }
    /// Folders and recovery key can be changed once a backup is fully set up.
    private var canEditBackup: Bool {
        guard !store.glazeBackups.isEmpty else { return false }
        if case .needsSetupFinish = store.overall { return false }
        if case .movedToAnotherMac = store.overall { return false } // not ours to change until taken over
        return true
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            StatusHeader(state: store.overall, now: now)
                .padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 12)

            if !backups.isEmpty {
                Divider().padding(.horizontal, 16)
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(backups) { backup in
                        BackupRow(backup: backup, now: now, daemonWorking: working,
                                  show: several ? { showSettings(backup.name) } : nil)
                    }
                }
                .padding(.horizontal, 16).padding(.vertical, 12)
            }

            if let hint = firstRunHint { hint.padding(.horizontal, 16).padding(.bottom, 12) }
            if store.pendingRecoveryKey != nil {
                InfoNote(symbol: "key.fill", tint: .orange, text: Strings.recoveryKeyNotSavedTitle)
                    .padding(.horizontal, 16).padding(.bottom, 12)
            }
            if store.updateNeeded {
                InfoNote(symbol: "arrow.down.circle", tint: .secondary, text: Strings.updateGlazeNote)
                    .padding(.horizontal, 16).padding(.bottom, 12)
            }

            if let m = store.message {
                MessageLine(message: m).padding(.horizontal, 16).padding(.bottom, 10)
            }

            Divider().padding(.horizontal, 16)
            primaryButton.padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 8)
            VStack(alignment: .leading, spacing: 0) {
                if store.overall == .needsFullDiskAccess {
                    MenuItem(title: "Back Up Now", symbol: "arrow.up.circle", enabled: store.canAct, action: actions.backUpNow)
                }
                if showsPauseToggle {
                    Toggle(isOn: Binding(get: { store.isPaused }, set: { _ in actions.togglePause() })) {
                        Label("Pause Backups", systemImage: "pause.circle")
                    }
                    .toggleStyle(.switch).controlSize(.small)
                    .disabled(!store.canAct)
                    .padding(.horizontal, 8).padding(.vertical, 4)
                }
                MenuItem(title: "Restore Files…", symbol: "arrow.counterclockwise",
                         enabled: !store.glazeBackups.isEmpty, action: actions.restoreFile)
                MenuItem(title: "Open Logs…", symbol: "doc.text.magnifyingglass", action: actions.openLogs)
                if store.pendingRecoveryKey != nil || !backups.isEmpty {
                    Divider().padding(.vertical, 4)
                    if store.pendingRecoveryKey != nil {
                        MenuItem(title: "Show Recovery Key…", symbol: "key.fill") { open(.showRecoveryKey) }
                    }
                    if several {
                        MenuItem(title: "Add Backup…", symbol: "plus") { open(.addBackup(copyingFoldersFrom: nil)) }
                        MenuItem(title: "Manage Backups…", symbol: "slider.horizontal.3") { showSettings(nil) }
                    } else if !backups.isEmpty {
                        if canEditBackup {
                            MenuItem(title: "Choose Folders…", symbol: "folder.badge.gearshape") { chooseFolders() }
                            MenuItem(title: "New Recovery Key…", symbol: "key") { newRecoveryKey() }
                        }
                        MenuItem(title: "Settings…", symbol: "gearshape", shortcut: "⌘,", key: ",") { showSettings(nil) }
                    }
                }
                Divider().padding(.vertical, 4)
                MenuItem(title: "Quit Glaze", symbol: "power", shortcut: "⌘Q", key: "q", action: actions.quit)
            }
            .padding(.horizontal, 8).padding(.bottom, 8)
        }
        .frame(width: 330)
        .background { if observesWindow { WindowVisibility { store.setMenuVisible($0) } } }
    }

    /// Pause is a switch while backups run or are paused; the states that can't back up have no use for it.
    private var showsPauseToggle: Bool {
        switch store.overall {
        case .notSetUp, .needsSetupFinish, .movedToAnotherMac, .daemonStopped: return false
        default: return true
        }
    }

    // MARK: Actions that open the setup window with a purpose

    private func open(_ request: SetupRequest) {
        store.requestSetup(request)
        actions.openSetup()
    }

    private func showSettings(_ backup: String?) {
        if let backup { store.selectedBackup = backup }
        actions.openSettings()
    }

    private func chooseFolders() {
        guard let name = BackupChooser.choose(backups: store.glazeBackups, title: "Which backup?",
                                              message: "Choose the backup whose folders you want to change.") else { return }
        open(.editFolders(backup: name))
    }

    private func newRecoveryKey() {
        guard let name = BackupChooser.choose(backups: store.glazeBackups, title: "Which backup?",
                                              message: "Choose the backup to create a new recovery key for.") else { return }
        open(.newRecoveryKey(backup: name))
    }

    /// Never start a daemon for a backup with no folders: finish setting it up instead.
    private func startOrFinish() {
        if let unfinished = store.incompleteBackup { open(.finishSetup(backup: unfinished.name)) }
        else { actions.startService() }
    }

    @ViewBuilder private var primaryButton: some View {
        if store.overall == .notSetUp {
            PrimaryButton(title: "Set Up Glaze…", symbol: "person.crop.circle.badge.plus", enabled: true, action: actions.openSetup)
        } else if case .needsSetupFinish(let name) = store.overall {
            PrimaryButton(title: "Finish setting up Glaze", symbol: "checklist", enabled: true) { open(.finishSetup(backup: name)) }
        } else if case .movedToAnotherMac(let name) = store.overall {
            PrimaryButton(title: "Take Over Backup…", symbol: "arrow.left.arrow.right", enabled: store.canTakeOver) { actions.takeOver(name) }
        } else if store.overall == .daemonStopped {
            PrimaryButton(title: store.isWorking ? "Starting…" : "Start Glaze Backups", symbol: "play.fill",
                          enabled: store.canStartService, action: startOrFinish)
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
            // A tinted SF Symbol: every state has its own shape, so status never depends on colour alone.
            Image(systemName: state.symbolName)
                .font(.largeTitle)
                .symbolRenderingMode(.hierarchical)
                .foregroundStyle(tone ?? Color.secondary)
                .glazeActivityPulse(isWorking, reduceMotion: reduceMotion)
                .frame(width: 40)
                .accessibilityHidden(true)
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

    private var isWorking: Bool {
        switch state { case .backingUp, .firstBackup: return true; default: return false }
    }

    /// nil means a neutral (secondary) glyph.
    private var tone: Color? {
        switch state {
        case .backedUp: return .green
        case .uploadedToBackblaze, .backedUpAndUploaded: return .blue
        case .needsFullDiskAccess, .needsAttention, .movedToAnotherMac, .needsSetupFinish: return .orange
        case .backingUp, .firstBackup: return .accentColor
        case .paused, .notSetUp, .daemonStopped: return nil
        }
    }
}

struct BackupRow: View {
    let backup: BackupStatus
    let now: Date
    var daemonWorking = false
    /// Opens this backup in Settings; nil when it is the only one.
    var show: (() -> Void)? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Text(backup.displayName).font(.body.weight(.medium)).lineLimit(1)
                if show != nil {
                    Text(backup.destinationName).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                } else if backup.isBackblaze {
                    Text("Backblaze").font(.caption).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
                if let show {
                    Button(action: show) { Image(systemName: "chevron.right") }
                        .buttonStyle(.borderless).accessibilityLabel("Show \(backup.displayName)")
                }
            }
            Text(detailLine).font(.callout).foregroundStyle(.secondary)
            if daemonWorking, backup.pending > 0, backup.files > 0 {
                ProgressView(value: Double(max(0, backup.files - backup.pending)), total: Double(backup.files))
                    .accessibilityLabel("Progress")
            }
            ForEach(backup.problemTexts(daemonWorking: daemonWorking), id: \.self) { p in
                Label { Text(p).font(.callout) } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                }
            }
            // An unplugged drive is expected: a calm line, no warning colour.
            ForEach(backup.absentDriveTexts, id: \.self) { t in
                Label { Text(t).font(.callout) } icon: { Image(systemName: "externaldrive") }
                    .foregroundStyle(.secondary)
            }
            if show == nil, let note = backup.destinationNote {
                Label { Text(note).font(.callout) } icon: { Image(systemName: "info.circle") }
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: show == nil ? .combine : .contain)
    }

    private var detailLine: String {
        [backup.isBackblaze ? backup.lastBackupText(now: now).replacingOccurrences(of: "Backed up", with: "Uploaded") : backup.lastBackupText(now: now), backup.pendingText].compactMap { $0 }.joined(separator: " · ")
    }
}

/// A line of status text with a leading symbol (recovery key not saved, update note).
struct InfoNote: View {
    let symbol: String
    let tint: Color
    let text: String
    var body: some View {
        Label { Text(text).font(.callout).foregroundStyle(.secondary) } icon: {
            Image(systemName: symbol).foregroundStyle(tint)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Reports whether the hosting window is on screen. `MenuBarExtra` keeps its content alive while the
/// panel is closed, so `onAppear` isn't enough: watch the window itself.
struct WindowVisibility: NSViewRepresentable {
    let onChange: (Bool) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onChange: onChange) }
    func makeNSView(context: Context) -> NSView {
        let v = Probe()
        v.coordinator = context.coordinator
        return v
    }
    func updateNSView(_ v: NSView, context: Context) { context.coordinator.onChange = onChange }

    final class Probe: NSView {
        weak var coordinator: Coordinator?
        override func viewDidMoveToWindow() { super.viewDidMoveToWindow(); coordinator?.attach(to: window) }
    }

    @MainActor final class Coordinator {
        var onChange: (Bool) -> Void
        private weak var window: NSWindow?
        private var tokens: [NSObjectProtocol] = []
        private var last: Bool?
        init(onChange: @escaping (Bool) -> Void) { self.onChange = onChange }

        func attach(to window: NSWindow?) {
            tokens.forEach(NotificationCenter.default.removeObserver)
            tokens = []
            self.window = window
            guard let window else { report(false); return }
            let nc = NotificationCenter.default
            for name in [NSWindow.didChangeOcclusionStateNotification, NSWindow.didBecomeKeyNotification,
                         NSWindow.didResignKeyNotification, NSWindow.didMiniaturizeNotification,
                         NSWindow.didDeminiaturizeNotification] {
                tokens.append(nc.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.evaluate() }
                })
            }
            tokens.append(nc.addObserver(forName: NSWindow.willCloseNotification, object: window, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.report(false) }
            })
            evaluate()
        }

        private func evaluate() {
            guard let w = window else { return report(false) }
            report(w.isVisible && w.occlusionState.contains(.visible) && !w.isMiniaturized)
        }

        private func report(_ visible: Bool) {
            guard visible != last else { return }
            last = visible
            onChange(visible)
        }
    }
}

struct MessageLine: View {
    let message: StatusStore.Message
    var body: some View {
        Label {
            // A bzclient error can be several lines; show what it says rather than a generic failure.
            Text(message.text).font(.callout).lineLimit(message.isError ? 8 : 3)
                .textSelection(.enabled)
        } icon: {
            Image(systemName: message.isError ? "xmark.octagon.fill" : "checkmark.circle")
                .foregroundStyle(message.isError ? Color.red : Color.green)
        }
    }
}

/// The one prominent action: a standard `.borderedProminent` button, which the system draws as
/// glass on macOS 26.
struct PrimaryButton: View {
    let title: String
    let symbol: String
    var enabled = true
    let action: () -> Void
    @Environment(\.glazeLegacyStyle) private var legacy

    var body: some View {
        Button(action: action) {
            Label(title, systemImage: symbol).frame(maxWidth: .infinity)
        }
        .buttonStyle(.borderedProminent)
        .glazeButtonShape(legacy: legacy)
        .controlSize(.large)
        .disabled(!enabled)
    }
}

/// A menu row: a standard borderless `Button` with an icon, a title and an optional shortcut.
struct MenuItem: View {
    let title: String
    let symbol: String
    var shortcut: String? = nil
    var key: KeyEquivalent? = nil
    var enabled = true
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Label(title, systemImage: symbol)
                Spacer(minLength: 0)
                if let shortcut { Text(shortcut).foregroundStyle(.secondary) }
            }
            .padding(.horizontal, 8).padding(.vertical, 4)
            .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .modifier(OptionalShortcut(key: key))
        .disabled(!enabled)
    }
}

private struct OptionalShortcut: ViewModifier {
    let key: KeyEquivalent?
    func body(content: Content) -> some View {
        if let key { content.keyboardShortcut(key, modifiers: .command) } else { content }
    }
}
