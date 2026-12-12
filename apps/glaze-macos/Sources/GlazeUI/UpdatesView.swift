import SwiftUI
import GlazeCore

/// Settings › Updates (docs/approach/app-updates.md#where-updates-show-settings--updates): the
/// one place for updates, in a fixed order.
///
/// 1. News, only when there is some: an update on offer (its notes, then the choice), its
///    download and install, a failed check (a notice, like every Settings error), or what
///    changed right after an update.
/// 2. This Mac's version, the last check, Check Now and Release Notes….
/// 3. The automatic-update choices.
///
/// A grouped `Form` of `Label`, `Text`, `ProgressView`, `Toggle` and system buttons (HIG:
/// Settings); release notes are formatted text, not rows. Sparkle checks, verifies and installs.
struct UpdatesPage: View {
    @ObservedObject var updates: UpdateController
    let version: String
    let now: Date
    @State private var showsAllNotes = false

    var body: some View {
        Form {
            if updates.isAvailable { news }
            Section { versionRow }
            if updates.isAvailable { automatic }
        }
        .formStyle(.grouped)
        .navigationTitle("Updates")
        .sheet(isPresented: $showsAllNotes) { AllReleaseNotes(changelog: updates.changelog) }
        // What changed after an update shows until the pane closes, then lives in Release Notes….
        .onDisappear { updates.acknowledgeWhatsNew() }
    }

    // MARK: News

    @ViewBuilder private var news: some View {
        if let offer = updates.phase.offer {
            Section {
                VStack(alignment: .leading, spacing: 12) {
                    header(offerTitle(offer), detail: offerDetail(offer), symbol: "arrow.down.circle",
                           notice: offer.isCritical ? .attention : nil)
                    if let release = offer.release, !release.isEmpty {
                        ReleaseNotesText(blocks: release.blocks, collapsedLimit: 6)
                    } else {
                        Text("No notes came with this update.").foregroundStyle(.secondary)
                    }
                }
                .padding(.vertical, 4)
                VStack(alignment: .leading, spacing: 10) {
                    Text(Strings.updateReassurance)
                        .font(.callout).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    actions(for: updates.phase)
                }
                .padding(.vertical, 4)
            }
        } else if case .failed(let message) = updates.phase {
            Section {
                NoticeRow(.error, "Couldn’t check for updates", detail: message) {
                    Button("Try Again") { updates.checkForUpdates() }
                }
            }
        } else if !updates.whatsNew.isEmpty, let from = updates.updatedFrom {
            Section {
                VStack(alignment: .leading, spacing: 12) {
                    header("Glaze was updated to \(updates.currentVersion)",
                           detail: "You had \(from). Here’s what changed.", symbol: "checkmark.circle")
                    let releases = updates.whatsNew
                    ForEach(releases) { release in
                        if releases.count > 1 {
                            Text(releaseTitle(release)).font(.subheadline.weight(.semibold))
                        }
                        ReleaseNotesText(blocks: release.blocks, collapsedLimit: releases.count > 1 ? 4 : 8)
                    }
                }
                .padding(.vertical, 4)
            }
        }
    }

    /// The news title. An important update takes the attention symbol and colour Settings uses
    /// for every notice (Notice.swift).
    private func header(_ title: String, detail: String?, symbol: String, notice: NoticeKind? = nil) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Label {
                Text(title)
            } icon: {
                if let notice {
                    Image(systemName: notice.symbol).foregroundStyle(notice.tint).accessibilityLabel(notice.spokenName)
                } else {
                    Image(systemName: symbol)
                }
            }
            .font(.headline)
            if let detail {
                Text(detail).font(.subheadline).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private func offerTitle(_ o: UpdateOffer) -> String {
        switch updates.phase {
        case .readyToInstall: return "Glaze \(o.version) is ready to install"
        default: return o.isCritical ? "Important update: Glaze \(o.version)" : "Glaze \(o.version) is available"
        }
    }

    private func offerDetail(_ o: UpdateOffer) -> String? {
        var parts: [String] = []
        if let d = o.date { parts.append("Released \(Strings.dateOnly(d)).") }
        if o.isCritical { parts.append("Marked important: please install it soon.") }
        if case .readyToInstall = updates.phase {
            parts.append("Glaze reopens in a few seconds. If you choose Later, it installs the next time Glaze quits.")
        }
        return parts.isEmpty ? nil : parts.joined(separator: " ")
    }

    /// The choice, or what's happening in its place.
    @ViewBuilder private func actions(for phase: UpdatePhase) -> some View {
        switch phase {
        case .available:
            HStack {
                Button("Skip This Version") { updates.respond(.skip) }
                Spacer()
                Button("Later") { updates.respond(.later) }
                Button("Install and Relaunch") { updates.respond(.install) }
                    .buttonStyle(.borderedProminent)
            }
        case .downloading(let o, let value):
            progress("Downloading Glaze \(o.version)…", value: value) {
                Button("Cancel") { updates.respond(.cancel) }
            }
        case .preparing(let o, let value):
            progress("Checking and preparing Glaze \(o.version)…", value: value) { EmptyView() }
        case .readyToInstall:
            HStack {
                Spacer()
                Button("Later") { updates.respond(.later) }
                Button("Install and Relaunch") { updates.respond(.install) }
                    .buttonStyle(.borderedProminent)
            }
        case .installing(let o):
            progress("Installing Glaze \(o.version)… Glaze will reopen.", value: nil) { EmptyView() }
        default:
            EmptyView()
        }
    }

    private func progress<Trailing: View>(_ title: String, value: Double?, @ViewBuilder trailing: () -> Trailing) -> some View {
        HStack(alignment: .bottom, spacing: 12) {
            VStack(alignment: .leading, spacing: 6) {
                Text(title)
                if let value { ProgressView(value: value) } else { ProgressView().progressViewStyle(.linear) }
            }
            trailing()
        }
    }

    // MARK: This Mac

    private var versionRow: some View {
        LabeledContent {
            HStack {
                Button("Release Notes…") { showsAllNotes = true }
                    .disabled(updates.changelog?.releases.isEmpty ?? true)
                if updates.isAvailable { checkControl }
            }
        } label: {
            Text("Glaze \(version)")
            Text(statusText).fixedSize(horizontal: false, vertical: true)
        }
    }

    /// What the last check found, in the version row's subtitle.
    private var statusText: String {
        if case .unavailable(let reason) = updates.availability { return reason }
        switch updates.phase {
        case .checking: return "Checking for updates…"
        case .upToDate(let at): return "Glaze is up to date. Checked \(Strings.relativeTime(from: at, now: now))."
        default: return "Last checked \(updates.lastCheckedText(now: now).lowercased())"
        }
    }

    @ViewBuilder private var checkControl: some View {
        switch updates.phase {
        case .checking:
            ProgressView().controlSize(.small).accessibilityLabel("Checking for updates")
        default:
            Button("Check Now") { updates.checkForUpdates() }
                .disabled(!updates.canCheckForUpdates || updates.phase.offer != nil)
        }
    }

    // MARK: Automatic updates

    private var automatic: some View {
        Section {
            Toggle("Check for updates automatically", isOn: Binding(
                get: { updates.automaticallyChecksForUpdates }, set: { updates.setAutomaticallyChecks($0) }))
            if updates.allowsAutomaticUpdates {
                Toggle("Download and install updates automatically", isOn: Binding(
                    get: { updates.automaticallyDownloadsUpdates }, set: { updates.setAutomaticallyDownloads($0) }))
                    .disabled(!updates.automaticallyChecksForUpdates)
            }
        } header: {
            Text("Automatic Updates")
        } footer: {
            FormFooter(Strings.updatesFooter)
        }
    }
}

func releaseTitle(_ release: Changelog.Release) -> String {
    "Glaze \(release.version)" + (release.date.map { " — \($0)" } ?? "")
}

/// One release's notes as formatted text, like an App Store "What's New": paragraphs, bulleted
/// items and subheadings in the order written. Long notes show their first blocks and a More…
/// link. Text only, with text styles; nothing here is a control except More….
struct ReleaseNotesText: View {
    let blocks: [Changelog.Block]
    var collapsedLimit: Int? = nil
    @State private var expanded = false

    private var shown: ArraySlice<Changelog.Block> {
        guard let limit = collapsedLimit, !expanded, blocks.count > limit else { return blocks[...] }
        return blocks.prefix(limit)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(shown.enumerated()), id: \.offset) { _, block in
                switch block {
                case .paragraph(let text):
                    Text(Self.inline(text)).fixedSize(horizontal: false, vertical: true)
                case .bullet(let text):
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text("•").foregroundStyle(.secondary).accessibilityHidden(true)
                        Text(Self.inline(text)).fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.leading, 4)
                case .heading(let text):
                    Text(Self.inline(text)).font(.subheadline.weight(.semibold))
                        .padding(.top, 4)
                        .accessibilityAddTraits(.isHeader)
                }
            }
            if shown.count < blocks.count {
                Button("More…") { expanded = true }
                    .buttonStyle(.link)
                    .accessibilityHint("Shows the rest of the release notes")
            }
        }
        .textSelection(.enabled)
    }

    /// Bold, italics, code and links; anything else as typed.
    static func inline(_ markdown: String) -> AttributedString {
        (try? AttributedString(markdown: markdown, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
            ?? AttributedString(markdown)
    }
}

/// Every release in the bundled changelog, newest first.
public struct AllReleaseNotes: View {
    let changelog: Changelog?
    @Environment(\.dismiss) private var dismiss

    public init(changelog: Changelog?) { self.changelog = changelog }

    public var body: some View {
        VStack(spacing: 0) {
            Form {
                ForEach(changelog?.releases ?? []) { release in
                    Section(releaseTitle(release)) {
                        ReleaseNotesText(blocks: release.blocks).padding(.vertical, 4)
                    }
                }
            }
            .formStyle(.grouped)
            Divider()
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
            .padding()
        }
        .frame(width: 520, height: 480)
    }
}
