import SwiftUI
import GlazeCore

/// What the Enter License field starts with. Only previews and snapshots pass one.
public struct LicenseDraft {
    public var text: String
    public var error: String?
    public var note: String?
    /// The note is a reason the link can't be added, not a question.
    public var noteIsProblem: Bool
    public init(text: String, error: String? = nil, note: String? = nil, noteIsProblem: Bool = false) {
        self.text = text; self.error = error; self.note = note; self.noteIsProblem = noteIsProblem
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
    @FocusState private var fieldFocused: Bool
    @Environment(\.openURL) private var openURL

    init(license: LicenseController, draft: LicenseDraft? = nil) {
        self.license = license
        _text = State(initialValue: draft?.text ?? "")
        _entryError = State(initialValue: draft?.error)
        _linkNote = State(initialValue: draft?.note)
        _linkNoteIsProblem = State(initialValue: draft?.noteIsProblem ?? false)
    }

    /// The field is there while Glaze is unregistered, and for a license that arrived by link.
    private var showsEntry: Bool { license.state.showsMarking || linkNote != nil }
    private var isEmpty: Bool { text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        Form {
            if let error = license.lastError {
                Section { NoticeLabel(.error, error) }
            }
            Section { status }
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
        .alert("Remove the license from this Mac?", isPresented: $confirmsRemoval) {
            Button("Remove", role: .destructive) { license.remove() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Glaze works the same without it. You can add it again from your license email.")
        }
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
        Section("Enter License") {
            HStack {
                TextField("License", text: $text, prompt: Text(Strings.licenseEnterPlaceholder))
                    .labelsHidden()
                    .font(.body.monospaced())
                    .focused($fieldFocused)
                    .onSubmit(add)
                    .onChange(of: text) { _ in entryError = nil }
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
        }
    }

    private func add() {
        guard !isEmpty else { return }
        do {
            try license.enter(text)
            text = ""; entryError = nil; linkNote = nil
        } catch let failure as LicenseEntryError {
            entryError = Strings.licenseEntryError(failure)
        } catch {
            entryError = Strings.licenseEntryError(.cantSave)
        }
    }

    /// A `glaze://license` link puts its text in the field and says so. Nothing is stored until
    /// the person presses Add License.
    private func takeLink() {
        guard let token = license.pendingToken else { return }
        text = token
        entryError = nil
        if case .invalid(let failure) = license.pendingLink {
            linkNote = Strings.licenseFailureReason(failure)
            linkNoteIsProblem = true
        } else {
            linkNote = Strings.licenseLinkFilledNote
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
