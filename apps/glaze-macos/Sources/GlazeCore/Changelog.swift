import Foundation

/// The release notes people read: `CHANGELOG.md` at the repository root, bundled in the app
/// (`Contents/Resources/CHANGELOG.md`), and each release's section embedded in the update feed
/// (docs/approach/app-updates.md#release-notes).
///
/// Each release is a short piece of Markdown, written for the person using Glaze, and shown as
/// one block of formatted text (like an App Store "What's New"):
///
///     ## 0.2.0 — 2026-12-20
///     Glaze now updates itself, and shows you what changed before you install.
///
///     - Backups switch to the new version on their own.
///     - **Fixed:** the menu no longer shows an old upload time.
///
///     ### For your own server
///     - A paragraph, bullets and `###` subheadings, in any order.
///
/// Inline Markdown (bold, italics, code, links) works in every block. `## Unreleased` is skipped.
/// Text before the first `##` is the file's own introduction.
public struct Changelog: Equatable {
    /// One piece of a release's notes, in the order written. Text is inline Markdown.
    public enum Block: Equatable {
        case paragraph(String)
        case bullet(String)
        case heading(String)
    }

    public struct Release: Equatable, Identifiable {
        public var version: String
        public var date: String?
        public var blocks: [Block]
        public var id: String { version }

        public init(version: String, date: String? = nil, blocks: [Block] = []) {
            self.version = version; self.date = date; self.blocks = blocks
        }

        public var isEmpty: Bool { blocks.isEmpty }
        /// The list items, in order.
        public var bullets: [String] { blocks.compactMap { if case .bullet(let t) = $0 { t } else { nil } } }
        /// The paragraphs, in order.
        public var paragraphs: [String] { blocks.compactMap { if case .paragraph(let t) = $0 { t } else { nil } } }
    }

    public var releases: [Release]

    public init(releases: [Release]) { self.releases = releases }

    /// Parses `CHANGELOG.md`, or one release's notes without a heading (from the update feed),
    /// which come back as a single release named `version`.
    public static func parse(_ markdown: String, version: String = "") -> Changelog {
        var releases: [Release] = []
        var current: Release? = markdown.contains("\n## ") || markdown.hasPrefix("## ") ? nil : Release(version: version)
        var skipping = false
        /// Whether the next plain line continues the last block (no blank line in between).
        var open = false

        func finish() {
            if let c = current, !skipping, !c.isEmpty || !c.version.isEmpty { releases.append(c) }
            current = nil
        }

        for raw in markdown.components(separatedBy: .newlines) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if raw.hasPrefix("## ") {
                finish()
                let (v, d) = heading(String(raw.dropFirst(3)))
                skipping = v.lowercased() == "unreleased"
                current = Release(version: v, date: d)
                open = false
                continue
            }
            guard current != nil else { continue }
            if line.isEmpty { open = false; continue }
            if line.hasPrefix("#") {
                let text = line.drop { $0 == "#" }.trimmingCharacters(in: .whitespaces)
                if !text.isEmpty { current!.blocks.append(.heading(text)) }
                open = false
                continue
            }
            if let marker = ["- ", "* ", "+ "].first(where: { line.hasPrefix($0) }) {
                current!.blocks.append(.bullet(String(line.dropFirst(marker.count))))
                open = true
                continue
            }
            if open, let last = current!.blocks.last {
                switch last {
                case .paragraph(let t): current!.blocks[current!.blocks.count - 1] = .paragraph(t + " " + line)
                case .bullet(let t): current!.blocks[current!.blocks.count - 1] = .bullet(t + " " + line)
                case .heading: current!.blocks.append(.paragraph(line))
                }
            } else {
                current!.blocks.append(.paragraph(line))
            }
            open = true
        }
        finish()
        return Changelog(releases: releases.filter { !$0.isEmpty || !$0.version.isEmpty })
    }

    /// "0.2.0 — 2026-12-20", "0.2.0 - 2026-12-20", "[0.2.0] (2026-12-20)".
    static func heading(_ text: String) -> (String, String?) {
        var t = text.trimmingCharacters(in: .whitespaces)
        for sep in [" — ", " – ", " - ", " ("] {
            if let r = t.range(of: sep) {
                let date = t[r.upperBound...].trimmingCharacters(in: CharacterSet(charactersIn: " ()"))
                t = String(t[..<r.lowerBound])
                return (t.trimmingCharacters(in: CharacterSet(charactersIn: "[] ")), date.isEmpty ? nil : date)
            }
        }
        return (t.trimmingCharacters(in: CharacterSet(charactersIn: "[] ")), nil)
    }

    public func release(_ version: String) -> Release? { releases.first { $0.version == version } }

    /// The releases after `previous` up to and including `current`, newest first: what changed
    /// since the version someone had before an update.
    public func releases(after previous: String, through current: String) -> [Release] {
        releases.filter {
            Self.compare($0.version, previous) == .orderedDescending && Self.compare($0.version, current) != .orderedDescending
        }
    }

    /// Dotted numeric comparison: "0.10.0" > "0.9.1"; "1.0" == "1.0.0".
    public static func compare(_ a: String, _ b: String) -> ComparisonResult {
        let pa = a.split(separator: ".").map { Int($0.prefix { $0.isNumber }) ?? 0 }
        let pb = b.split(separator: ".").map { Int($0.prefix { $0.isNumber }) ?? 0 }
        for i in 0..<max(pa.count, pb.count) {
            let x = i < pa.count ? pa[i] : 0, y = i < pb.count ? pb[i] : 0
            if x != y { return x < y ? .orderedAscending : .orderedDescending }
        }
        return .orderedSame
    }

    /// The app's own `CHANGELOG.md`, or nil outside a bundle that ships one.
    public static func bundled(_ bundle: Bundle = .main) -> Changelog? {
        guard let url = bundle.url(forResource: "CHANGELOG", withExtension: "md"),
              let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        return parse(text)
    }
}
