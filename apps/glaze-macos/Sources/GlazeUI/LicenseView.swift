import SwiftUI
import GlazeCore

/// What the Enter License field starts with. Only previews and snapshots pass one.
public struct LicenseDraft {
    public var text: String
    public var error: String?
    public var note: String?
    /// The note is a reason the link can't be added, not a question.
    public var noteIsProblem: Bool
    /// "Use a Different License…" was pressed: the field shows while a license is stored.
    public var replacing: Bool
    public init(text: String = "", error: String? = nil, note: String? = nil, noteIsProblem: Bool = false, replacing: Bool = false) {
        self.text = text; self.error = error; self.note = note; self.noteIsProblem = noteIsProblem; self.replacing = replacing
    }
}

/// Settings › License (docs/approach/licensing.md, "The apps › macOS"). A grouped `Form` of
/// `Text`, `TextField`, `Button`, `ProgressView` and an alert (HIG: Settings, Text fields). A supporter
/// license only removes the quiet "Unregistered" marking; nothing here gates a feature.
struct LicensePage: View {
    @ObservedObject var license: LicenseController
    @State private var confirmsRemoval = false
    @State private var text: String
    @State private var entryError: String?
    @State private var linkNote: String?
    @State private var linkNoteIsProblem = false
    /// "Use a Different License…" shows the field while a license is stored.
    @State private var replacing: Bool
    @FocusState private var fieldFocused: Bool
    @Environment(\.openURL) private var openURL

    init(license: LicenseController, draft: LicenseDraft? = nil) {
        self.license = license
        _text = State(initialValue: draft?.text ?? "")
        _entryError = State(initialValue: draft?.error)
        _linkNote = State(initialValue: draft?.note)
        _linkNoteIsProblem = State(initialValue: draft?.noteIsProblem ?? false)
        _replacing = State(initialValue: draft?.replacing ?? false)
    }

    /// The field is there while Glaze is unregistered, for a license that arrived by link and waits
    /// for a yes, and after Use a Different License….
    private var showsEntry: Bool { license.state.showsMarking || linkNote != nil || replacing }
    private var isEmpty: Bool { text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        Form {
            if let error = license.lastError {
                Section { NoticeLabel(.error, error) }
            }
            Section {
                status
                if case .supporter(let p) = license.state {
                    LabeledContent(Strings.licensePaidThroughLabel, value: Strings.licensePaidThrough(p.pt, now: license.today))
                }
                if let email = license.state.payload?.email {
                    // The address the license was bought with: what Find My License and Manage
                    // Subscription ask for. Selectable so it can be copied.
                    LabeledContent(Strings.licenseEmailLabel) { Text(email).textSelection(.enabled) }
                }
                if let result = license.lastResult {
                    NoticeLabel(.success, result)
                }
            }
            if license.state.showsMarking { support }
            if showsEntry { entry }
            if license.token != nil { stored }
            Section {
                Button("Find My License…") { openURL(LicenseLinks.recover) }
            } footer: {
                FormFooter("We email every license bought with your address.")
            }
        }
        .formStyle(.grouped)
        .navigationTitle("License")
        .task { await license.refreshIfDue() }
        .onAppear(perform: takeLink)
        .onChange(of: license.pendingToken) { _ in takeLink() }
        .onChange(of: license.lastResult) { announce($0) }
        .onChange(of: license.lastError) { announce($0) }
        .onChange(of: entryError) { announce($0) }
        .alert("Remove the license from this Mac?", isPresented: $confirmsRemoval) {
            Button("Remove", role: .destructive) { license.remove() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Glaze works the same without it. You can add it again from your license email.")
        }
    }

    /// Results and errors show as plain text; say them aloud for VoiceOver when they appear.
    private func announce(_ message: String?) {
        if let message { announceToVoiceOver(message) }
    }

    // MARK: Status

    private var status: some View {
        let texts = VStack(alignment: .leading, spacing: 2) {
            Text(Strings.licenseStatusTitle(license.state)).font(.headline)
            Text(Strings.licenseStatusDetail(license.state))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        let described = Group {
            if case .supporter = license.state {
                Label { texts } icon: {
                    Image(systemName: "heart.fill").foregroundStyle(.secondary).accessibilityHidden(true)
                }
            } else {
                texts
            }
        }
        .accessibilityElement(children: .combine)
        return HStack(alignment: .center) {
            described
            if showsCheck {
                Spacer(minLength: 12)
                if license.isChecking { ProgressView().controlSize(.small).accessibilityLabel("Checking the license") }
                Button("Check License") { Task { await license.checkNow() } }
                    .disabled(license.isChecking)
            }
        }
    }

    // MARK: Buying and entering

    private var support: some View {
        Section {
            HStack {
                Button("\(Strings.licensePlanPersonal)…") { openURL(LicenseLinks.buy("personal")) }
                Button("\(Strings.licensePlanFamily)…") { openURL(LicenseLinks.buy("family")) }
            }
        } header: {
            Text("Support Glaze")
        } footer: {
            FormFooter("A yearly subscription. Family covers up to 6 computers in one household. Buying opens a checkout page in your browser.")
        }
    }

    private var entry: some View {
        Section {
            HStack {
                TextField("License", text: $text, prompt: Text(Strings.licenseEnterPlaceholder))
                    .labelsHidden()
                    .font(.body.monospaced())
                    .focused($fieldFocused)
                    .onSubmit(add)
                    .onChange(of: text) { _ in entryError = nil }
                if !license.state.showsMarking {
                    Button("Cancel", action: cancelEntry)
                }
                Button("Add License", action: add).disabled(isEmpty)
            }
            if let entryError {
                NoticeLabel(.error, entryError)
            } else if let linkNote {
                if linkNoteIsProblem {
                    NoticeLabel(.attention, linkNote)
                } else {
                    Text(linkNote).font(.callout).foregroundStyle(.secondary)
                }
            }
        } header: {
            Text("Enter License")
        } footer: {
            if !license.state.showsMarking { FormFooter("Adding a license replaces the current one.") }
        }
    }

    private func add() {
        guard !isEmpty else { return }
        do {
            try license.enter(text)
            text = ""; entryError = nil; linkNote = nil; replacing = false
        } catch let failure as LicenseEntryError {
            entryError = Strings.licenseEntryError(failure)
        } catch {
            entryError = Strings.licenseEntryError(.cantSave)
        }
    }

    private func cancelEntry() {
        text = ""; entryError = nil; linkNote = nil; linkNoteIsProblem = false; replacing = false
    }

    /// A `glaze://license` link that wasn't added at once (another valid license is stored, or it
    /// can't be added) puts its text in the field and says why. Nothing is stored until the person
    /// presses Add License.
    private func takeLink() {
        guard let token = license.pendingToken else { return }
        text = token
        entryError = nil
        switch license.pendingLink {
        case .invalid(let failure):
            linkNote = Strings.licenseFailureReason(failure)
            linkNoteIsProblem = true
        case .valid(let payload) where !payload.covers(license.product):
            linkNote = Strings.licenseEntryError(.notForThisApp(payload))
            linkNoteIsProblem = true
        default:
            linkNote = Strings.licenseLinkReplaceNote
            linkNoteIsProblem = false
        }
        license.dismissPendingLink()
        fieldFocused = true
    }

    // MARK: A stored license

    private var stored: some View {
        Section {
            HStack {
                Button("Manage Subscription…") { openURL(LicenseLinks.manage) }
                Button("Use a Different License…") { replacing = true; fieldFocused = true }
                Button("Remove License…", role: .destructive) { confirmsRemoval = true }
            }
        }
    }

    /// Check License sits in the status row, for a license that can be re-checked.
    private var showsCheck: Bool {
        guard license.token != nil else { return false }
        switch license.state {
        case .supporter, .ended: return true
        case .unregistered, .otherApp, .notValid: return false
        }
    }
}
