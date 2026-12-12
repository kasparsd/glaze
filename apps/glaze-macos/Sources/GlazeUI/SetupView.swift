import SwiftUI
import AppKit
import GlazeCore

public enum FolderPicker {
    /// Directories only, several at once, as a sheet on the window that asked.
    @MainActor public static func choose(_ done: @escaping @MainActor ([String]) -> Void) {
        NSApp.activate(ignoringOtherApps: true)
        let p = NSOpenPanel()
        p.message = "Choose the folders to back up."
        p.prompt = "Add"
        p.canChooseFiles = false
        p.canChooseDirectories = true
        p.allowsMultipleSelection = true
        let finish: (NSApplication.ModalResponse) -> Void = { response in
            let paths = response == .OK ? p.urls.map(\.path) : []
            Task { @MainActor in done(paths) }
        }
        if let window = NSApp.keyWindow ?? NSApp.mainWindow {
            p.beginSheetModal(for: window, completionHandler: finish)
        } else {
            p.begin(completionHandler: finish)
        }
    }
}

/// Setup, shown in its own window (`SetupWindow`). A first run asks what the person came to do
/// (HIG: Onboarding). Signing in is one page: choose where the backup goes and sign in below.
/// Then the recovery key and the folders.
public struct SetupView: View {
    @ObservedObject var setup: SetupCoordinator
    let onClose: () -> Void
    let pickFolders: @MainActor (@escaping @MainActor ([String]) -> Void) -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var focus: Field?
    @State private var askingAboutKey = false

    private enum Field { case server, email, password, code }

    /// `onClose` runs when the sheet should go away: finished, or cancelled.
    public init(setup: SetupCoordinator, onClose: @escaping () -> Void = {},
                pickFolders: @escaping @MainActor (@escaping @MainActor ([String]) -> Void) -> Void = FolderPicker.choose) {
        self.setup = setup; self.onClose = onClose; self.pickFolders = pickFolders
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            // The same left edge as the heading. A grouped form brings `formMargin` of its own.
            content.padding(.top, 8).padding(.horizontal, margin - formMargin)
            footer.padding(.top, 32).padding(.horizontal, margin)
        }
        .padding(.top, 24)
        .padding(.bottom, 32)
        // Width is fixed; the sheet's height follows the step's content.
        .frame(width: 520, alignment: .topLeading)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear(perform: moveFocus)
        .onChange(of: setup.step) { step in
            if step == .done { onClose() } else { moveFocus() }
        }
        .onChange(of: setup.errorMessage) { _ in moveFocus() }
        .alert(Strings.notBuiltTitle, isPresented: $setup.isShowingNotBuilt) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(Strings.notBuiltDetail)
        }
        .alert(Strings.recoveryKeyNotSavedTitle, isPresented: $askingAboutKey) {
            Button("Cancel", role: .cancel) { setup.showRecoveryKey() }
            Button("Close Anyway", role: .destructive, action: onClose)
        } message: {
            Text(Strings.recoveryKeyNotSavedDetail)
        }
    }

    /// The next keystroke goes where it is needed. Waits a turn: the field may not exist yet.
    private func moveFocus() {
        DispatchQueue.main.async {
            switch setup.step {
            case .code: focus = .code
            case .signIn:
                if setup.choice == .glazeServer && setup.serverURL.isEmpty { focus = .server }
                else if setup.email.isEmpty { focus = .email }
                else { focus = .password }
            default: break
            }
        }
    }

    /// A key nobody confirmed saving can't be recovered later, so closing then asks first.
    private func cancel() {
        if setup.hasUnsavedRecoveryKey { askingAboutKey = true } else { onClose() }
    }

    // MARK: Header

    private var info: (symbol: String, title: String, subtitle: String) {
        let what = setup.isBackblaze ? "What should Glaze upload?" : "What should Glaze back up?"
        switch setup.step {
        case .welcome:
            return ("", Strings.welcomeTitle, Strings.welcomeIntro)
        case .takeover:
            return ("arrow.triangle.2.circlepath", Strings.takeoverTitle, Strings.takeoverIntro)
        case .signIn, .code:
            if setup.purpose == .addBackup {
                return ("plus.circle.fill", "Add a backup", "Where should Glaze keep it? Your other backups carry on as they are.")
            }
            return ("externaldrive.badge.icloud", Strings.backUpTitle, Strings.backUpQuestion)
        case .recoveryKey:
            if case .recoveryKey = setup.purpose { return ("key.fill", "Your new recovery key", Strings.newRecoveryKeyExplanation) }
            return ("key.fill", "Your recovery key", Strings.recoveryKeyExplanation)
        case .fullDiskAccess:
            if setup.accessGranted { return ("checkmark.shield.fill", Strings.accessGrantedTitle, Strings.accessGrantedDetail) }
            if setup.accessPartial {
                return ("exclamationmark.shield.fill", Strings.accessPartialTitle,
                        Strings.accessPartialDetail(setup.accessPlaces.filter { $0.readable == false }.map(\.name)))
            }
            switch setup.afterAccess {
            case .takeoverCheck: return ("lock.shield.fill", Strings.accessTitle, Strings.accessIntroTakeover)
            case .finishing: return ("lock.shield.fill", Strings.accessTitle, Strings.accessIntroFolders(backblaze: setup.isBackblaze))
            case .close: return ("lock.shield.fill", Strings.accessTitleAgain, Strings.accessIntroAgain)
            }
        case .newKeyIntro:
            return ("key.fill", Strings.newRecoveryKeyTitle,
                    setup.registration?.recovery == "not_set_up" ? Strings.newRecoveryKeyDetailFirst : Strings.newRecoveryKeyDetail)
        case .folders, .finishing, .done:
            if setup.purpose == .addBackup {
                return ("folder.fill", "What should go in “\(setup.effectiveName)”?", "A folder can be in more than one backup, so you have a second copy somewhere else.")
            }
            if setup.tookOver { return ("folder.fill", what, Strings.takeoverFoldersDetail) }
            if case .finishSetup = setup.purpose {
                return ("folder.fill", what, "Your backup is registered, but no folders are chosen yet. Your whole home folder is a good start.")
            }
            return ("folder.fill", what, "Choose the folders to protect. Your whole home folder is a good start.")
        }
    }

    /// One margin for the whole window: heading, content and buttons share both edges (HIG: Layout).
    private let margin: CGFloat = 40
    private let formMargin: CGFloat = 20

    /// Every page is headed the same way, like Apple's Migration Assistant: icon, title, help text.
    private var header: some View {
        let i = info
        return VStack(alignment: .leading, spacing: 8) {
            Group {
                if setup.step == .welcome { appIcon } else { stepIcon(i.symbol) }
            }
            .frame(height: iconSize, alignment: .bottom)
            .padding(.bottom, 8)
            Text(i.title).font(.title2.weight(.semibold)).accessibilityAddTraits(.isHeader)
            Text(i.subtitle).font(.body).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, margin)
        .accessibilityElement(children: .contain)
    }

    private let iconSize: CGFloat = 64

    /// The system's own copy of the app icon, so it follows the person's icon appearance
    /// (HIG: App icons).
    private var appIcon: some View {
        Image(nsImage: NSApplication.shared.applicationIconImage)
            .resizable()
            .frame(width: iconSize, height: iconSize)
            // An app icon has clear space around its shape (100 of 1024 points a side). Pull it
            // out by that much so the shape lines up with the text.
            .padding(.leading, -iconSize * 100 / 1024)
            .accessibilityHidden(true)
    }

    private func stepIcon(_ symbol: String) -> some View {
        Image(systemName: symbol)
            .resizable()
            .aspectRatio(contentMode: .fit)
            .symbolRenderingMode(.hierarchical)
            .foregroundStyle(Color.accentColor)
            .frame(width: 56, height: 44, alignment: .leading)
            .glazeSymbolReplace(reduceMotion: reduceMotion)
            .accessibilityHidden(true)
    }

    // MARK: Content

    @ViewBuilder private var content: some View {
        switch setup.step {
        case .welcome: welcomeContent.padding(.horizontal, formMargin)
        case .takeover: takeoverContent
        case .signIn, .code: signInContent
        case .folders, .finishing, .done: foldersContent
        case .recoveryKey: recoveryContent.padding(.horizontal, formMargin)
        case .fullDiskAccess: accessContent
        case .newKeyIntro:
            VStack(alignment: .leading, spacing: 8) {
                if let e = setup.errorMessage { ProblemLine(text: e) }
                if setup.isBusy { BusyLine(text: "Creating your new recovery key…") }
            }
            .padding(.horizontal, formMargin)
        }
    }

    /// A grouped `Form` that is as tall as its rows, so the sheet can follow the content.
    private func form<C: View>(@ViewBuilder _ content: () -> C) -> some View {
        Form(content: content)
            .formStyle(.grouped)
            .scrollDisabled(true)
            .scrollContentBackground(.hidden)
    }

    // MARK: Welcome

    /// One question with one-line choices, as in Migration Assistant (HIG: Onboarding; Radio buttons).
    private var welcomeContent: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(Strings.welcomeQuestion)
            Picker(Strings.welcomeQuestion, selection: $setup.intent) {
                ForEach(setup.intents, id: \.self) { intent in
                    Text(Strings.intentTitle(intent, hasBackblazeApp: setup.hasBackblazeApp)).tag(intent)
                }
            }
            .pickerStyle(.radioGroup).labelsHidden()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.top, 16)
    }

    // MARK: Taking over

    private var takeoverContent: some View {
        form {
            Section {
                takeoverStep(1, Strings.takeoverStepCheck, Strings.takeoverStepCheckDetail,
                             done: setup.takeoverFindings != nil)
                takeoverStep(2, Strings.takeoverStepQuit, Strings.takeoverStepQuitDetail)
                takeoverStep(3, Strings.takeoverStepCarryOn, Strings.takeoverStepCarryOnDetail)
            }
            if let found = setup.takeoverFindings {
                Section {
                    LabeledContent("Already uploaded", value: Strings.filesAndSize(found.unchanged, found.unchangedBytes))
                    LabeledContent("Changed since", value: Strings.filesAndSize(found.changed, found.changedBytes))
                } header: {
                    Text("Found on This Mac")
                }
            }
            if let problem = setup.takeoverProblem {
                Section {
                    ProblemLine(text: problem.message)
                    if problem.needsFullDiskAccess {
                        Button(Strings.accessMenuItem, action: setup.allowFullDiskAccess)
                    }
                }
            }
            if setup.isBusy {
                Section { BusyLine(text: setup.isTakingOver ? Strings.takeoverApplying : Strings.takeoverChecking) }
            }
        }
    }

    private func takeoverStep(_ number: Int, _ title: String, _ detail: String?, done: Bool = false) -> some View {
        Label {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).fixedSize(horizontal: false, vertical: true)
                if let detail {
                    Text(detail).font(.callout).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        } icon: {
            Image(systemName: done ? "checkmark.circle.fill" : "\(number).circle")
                .foregroundStyle(done ? Color.green : Color.secondary)
        }
        .accessibilityElement(children: .combine)
        .accessibilityValue(done ? "Done" : "")
    }

    // MARK: Full Disk Access

    /// What can't be read, the steps for this Mac's System Settings, and a waiting line: Glaze
    /// notices the grant by itself (HIG: Privacy, explain before the system asks). Rows and labels
    /// only; no picture of System Settings, which would go stale with each macOS.
    private var accessContent: some View {
        form {
            let places = setup.accessPlaces
            if !places.isEmpty {
                Section {
                    ForEach(places) { place in
                        LabeledContent {
                            if place.readable == true {
                                Label(Strings.accessReadable, systemImage: "checkmark")
                                    .foregroundStyle(.green)
                            }
                        } label: {
                            Label(place.name, systemImage: place.symbolName)
                        }
                    }
                } header: {
                    if !setup.accessGranted {
                        Text(setup.accessPartial ? Strings.accessPlacesHeader : Strings.accessCantReadHeader)
                    }
                }
            }
            if !setup.accessGranted {
                Section {
                    ForEach(Array(Strings.accessSteps(setup.accessFlow).enumerated()), id: \.offset) { i, text in
                        takeoverStep(i + 1, text, nil, done: i == 0 && setup.openedPrivacySettings)
                    }
                } header: {
                    Text(Strings.accessStepsHeader)
                } footer: {
                    VStack(alignment: .leading, spacing: 6) {
                        if setup.accessFlow == .chooseOrBypass {
                            Text(Strings.accessWhyBypass(takeover: setup.afterAccess == .takeoverCheck))
                        }
                        Text(Strings.accessQuitLater)
                    }
                    .font(.callout).foregroundStyle(.secondary)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                if setup.openedPrivacySettings {
                    Section { BusyLine(text: Strings.accessWaiting) }
                }
            } else if setup.restartedService {
                Section {
                    Text(Strings.accessRestarted).font(.callout).foregroundStyle(.secondary)
                }
            }
        }
    }

    private func openPrivacySettings() {
        NSWorkspace.shared.open(Strings.privacySettingsURL)
        setup.didOpenPrivacySettings()
    }

    // MARK: Signing in

    private var isEnteringCode: Bool { if case .code = setup.step { return true } else { return false } }
    /// The details can't change while a sign-in is under way.
    private var isLocked: Bool { isEnteringCode || setup.isBusy }

    private var signInContent: some View {
        VStack(alignment: .leading, spacing: 8) {
            destination(.backblaze, Strings.backblazeChoiceTitle,
                        setup.purpose != .addBackup && setup.hasBackblazeApp
                            ? "\(Strings.backblazeChoiceDetail) \(Strings.backblazeBesideDetail)"
                            : Strings.backblazeChoiceDetail,
                        link: Strings.backblazeLink)
            destination(.glazeServer, Strings.glazeChoiceTitle, Strings.glazeChoiceDetail, link: Strings.glazeLink)
        }
        .padding(.top, 12)
    }

    /// One destination, with its sign-in fields indented under it while it is selected, as in macOS's
    /// own dialogs (HIG: Radio buttons; Layout). A radio group can't hold views between its options,
    /// so each option is a system radio group of its own, sharing one selection.
    @ViewBuilder private func destination(_ choice: SetupCoordinator.DestinationChoice, _ title: String,
                                          _ detail: String, link: (title: String, url: URL)) -> some View {
        Picker(title, selection: $setup.choice) {
            choiceLabel(title, detail).tag(choice)
        }
        .pickerStyle(.radioGroup).labelsHidden()
        .disabled(isLocked)
        .padding(.horizontal, formMargin)
        if setup.choice == choice {
            Link(link.title, destination: link.url).font(.callout)
                .padding(.leading, formMargin + 19)
            // The form brings its own margins; the extra lines it up with the label above.
            form { Section { credentials } }
                .padding(.leading, 19)
                .padding(.vertical, -12)
        }
    }

    private func choiceLabel(_ title: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
            Text(detail).font(.callout).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    @ViewBuilder private var credentials: some View {
        // An error sits next to what it is about (HIG: Writing).
        if !isEnteringCode, let e = setup.errorMessage { ProblemLine(text: e) }
        if !isEnteringCode, setup.isNameTaken { ProblemLine(text: "You already have a backup with this name.") }
        Group {
            if setup.choice == .glazeServer {
                TextField("Server", text: $setup.serverURL, prompt: Text("https://backup.example.com"))
                    .focused($focus, equals: .server)
            }
            TextField("Email", text: $setup.email, prompt: Text("name@example.com"))
                .textContentType(.username)
                .focused($focus, equals: .email)
            SecureField("Password", text: $setup.password, prompt: Text("Required"))
                .textContentType(.password)
                .focused($focus, equals: .password)
            if setup.purpose == .addBackup {
                TextField("Name", text: $setup.displayName, prompt: Text(setup.defaultDisplayName))
            }
        }
        .disableAutocorrection(true)
        .disabled(isLocked)
        // Whether there is a second factor, and which, isn't known until the server asks.
        if case .code(let type) = setup.step {
            if let e = setup.errorMessage { ProblemLine(text: e) }
            HStack(alignment: .firstTextBaseline) {
                Text(Strings.challengePrompt(type) + ".").font(.callout).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer()
                if type == "sms" {
                    if setup.codeResent {
                        Text("Sent a new one.").font(.callout).foregroundStyle(.secondary)
                    } else {
                        Button("Send a New Code", action: setup.resendCode).buttonStyle(.link).disabled(setup.isBusy)
                    }
                }
            }
            TextField("Code", text: $setup.answer, prompt: Text("6 digits"))
                .textContentType(.oneTimeCode)
                .disableAutocorrection(true)
                .focused($focus, equals: .code)
        }
        if setup.isBusy { BusyLine(text: isEnteringCode ? "Checking…" : "Signing in…") }
    }

    // MARK: Folders

    private var isStarting: Bool { setup.step == .finishing && setup.errorMessage == nil }

    private var foldersContent: some View {
        form {
            if let e = setup.errorMessage { Section { ProblemLine(text: e) } }
            Section {
                ForEach(setup.folders, id: \.self) { path in
                    LabeledContent {
                        // A bordered button: borderless draws bare grey text that doesn't read as a control.
                        Button("Remove", role: .destructive) { setup.removeFolder(path) }
                            .buttonStyle(.bordered).accessibilityLabel("Remove \(path)")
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
                ForEach(setup.folderNotes, id: \.self) { NoticeLabel(.attention, $0) }
                HStack {
                    Button("Add Folder…") { pickFolders { paths in Task { await setup.addPicked(paths) } } }
                    if !setup.existingBackups.isEmpty {
                        Menu("Same Folders As") {
                            ForEach(setup.existingBackups) { b in
                                Button(b.displayName) { setup.addFolders(from: b) }
                            }
                        }
                        .fixedSize()
                    }
                }
            } header: {
                Text("Folders")
            } footer: {
                if isStarting {
                    BusyLine(text: setup.finishStatus.isEmpty ? "Working…" : setup.finishStatus)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    Text(setup.tookOver ? Strings.takeoverDoneDetail
                         : setup.isBackblaze ? Strings.setupDoneDetailBackblaze : Strings.backgroundHint)
                        .font(.callout).foregroundStyle(.secondary)
                        .multilineTextAlignment(.leading)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            // After a failure the list can be changed before trying again.
            .disabled(isStarting)
        }
    }

    private var recoveryContent: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let w = setup.recoveryWarning {
                Label { Text(w).font(.callout).fixedSize(horizontal: false, vertical: true) } icon: {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                }
            }
            RecoveryKeyBox(key: setup.recoveryKey ?? "", backup: setup.backupInUse, server: setup.serverDisplayName)
            Toggle("I've saved my recovery key", isOn: $setup.recoveryConfirmed).toggleStyle(.checkbox)
        }
        .padding(.top, 8)
    }

    // MARK: Footer

    /// Cancel is on every step until the work starts. It sits apart
    /// at the leading edge, so a click meant for Back or Continue can't close setup. The primary
    /// (default) action is on the right.
    private var footer: some View {
        HStack {
            if !isStarting {
                SetupButton(title: "Cancel", kind: .cancel,
                            enabled: !(setup.step == .newKeyIntro && setup.isBusy) && !setup.isTakingOver, action: cancel)
            }
            Spacer()
            switch setup.step {
            case .welcome:
                SetupButton(title: "Continue", kind: .primary, action: setup.continueFromWelcome)
            case .takeover:
                SetupButton(title: "Back", kind: .secondary, enabled: !setup.isTakingOver, action: setup.back)
                if setup.takeoverFindings == nil {
                    SetupButton(title: "Check Backup", kind: .primary, enabled: !setup.isBusy, action: setup.checkTakeover)
                } else {
                    SetupButton(title: "Take Over", kind: .primary, enabled: !setup.isBusy, action: setup.takeOver)
                }
            case .signIn:
                if setup.purpose == .setup {
                    SetupButton(title: "Back", kind: .secondary, enabled: !setup.isBusy, action: setup.back)
                }
                SetupButton(title: "Sign In", kind: .primary, enabled: setup.canSignIn, action: setup.signIn)
            case .code:
                SetupButton(title: "Back", kind: .secondary, action: setup.back)
                SetupButton(title: "Continue", kind: .primary, enabled: setup.canSubmitAnswer, action: setup.submitAnswer)
            case .folders, .done:
                SetupButton(title: setup.isBackblaze ? "Start Upload" : "Start Backup",
                            kind: .primary, enabled: !setup.folders.isEmpty, action: setup.continueFromFolders)
            case .finishing:
                if setup.errorMessage != nil {
                    SetupButton(title: "Try Again", kind: .primary, enabled: !setup.folders.isEmpty, action: setup.retryFinish)
                } else {
                    SetupButton(title: "Starting…", kind: .primary, enabled: false) {}
                }
            case .recoveryKey:
                SetupButton(title: "Continue", kind: .primary, enabled: setup.canContinueRecovery) { setup.continueFromRecoveryKey() }
            case .fullDiskAccess:
                if setup.afterAccess != .close && !setup.accessGranted {
                    SetupButton(title: "Back", kind: .secondary, action: setup.back)
                }
                if setup.accessGranted {
                    SetupButton(title: "Continue", kind: .primary, action: setup.continueFromAccess)
                } else {
                    // From the menu, Cancel already does what Not Now would.
                    if setup.afterAccess != .close {
                        SetupButton(title: setup.accessPartial ? Strings.accessCarryOnPartial : Strings.accessNotNow,
                                    kind: .secondary, action: setup.continueFromAccess)
                    }
                    SetupButton(title: Strings.accessOpenSettings, kind: .primary, action: openPrivacySettings)
                }
            case .newKeyIntro:
                // Stops the old key working at once, so it is neither prominent nor what Return does
                // (HIG: Buttons).
                SetupButton(title: "Create New Key", kind: .destructive, enabled: !setup.isBusy, action: setup.createNewRecoveryKey)
            }
        }
    }
}

/// An error, as plain text next to what it is about; the symbol means colour isn't the only signal.
struct ProblemLine: View {
    let text: String
    var body: some View {
        Label(text, systemImage: "exclamationmark.circle")
            .font(.callout)
            .foregroundStyle(.red)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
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
    enum Kind { case primary, secondary, cancel, destructive }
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
        case .destructive:
            Button(title, role: .destructive, action: action).buttonStyle(.bordered).glazeButtonShape(legacy: legacy)
                .controlSize(.large).disabled(!enabled)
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

