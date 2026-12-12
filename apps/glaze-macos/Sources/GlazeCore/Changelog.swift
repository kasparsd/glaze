import Foundation

/// The release notes people read: `CHANGELOG.md` at the repository root, bundled in the app
/// (`Contents/Resources/CHANGELOG.md`), and each release's section embedded in the update feed
/// (docs/approach/app-updates.md#release-notes).
///
/// The format is deliberately small:
///
///     ## 0.2.0 — 2026-12-20
///     A line or two about the release (optional).
///     - **New:** something people can now do.
///     - **Fixed:** something that went wrong.
///
/// `## Unreleased` is skipped. Text before the first `##` is the file's own introduction.
public struct Changelog: Equatable {
    public struct Release: Equatable, Identifiable {
        public var version: String
        public var date: String?
        /// Plain paragraphs before the list, inline Markdown.
        public var summary: [String]
        /// One entry per list item, inline Markdown (`**New:**`, links, code).
        public var items: [String]
        public var id: String { version }

        public init(version: String, date: String? = nil, summary: [String] = [], items: [String] = []) {
            self.version = version; self.date = date; self.summary = summary; self.items = items
        }

        public var isEmpty: Bool { summary.isEmpty && items.isEmpty }
    }

    public var releases: [Release]

    public init(releases: [Release]) { self.releases = releases }

    /// Parses `CHANGELOG.md`, or one release's notes without a heading (from the update feed),
    /// which come back as a single release named `version`.
    public static func parse(_ markdown: String, version: String = "") -> Changelog {
        var releases: [Release] = []
        var current: Release? = markdown.contains("\n## ") || markdown.hasPrefix("## ") ? nil : Release(version: version)
        var skipping = false
        /// What a continuation line extends: the last list item, the last paragraph, or nothing.
        enum Open { case none, item, paragraph }
        var open = Open.none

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
                open = .none
                continue
            }
            guard current != nil, !line.hasPrefix("#") else { continue }
            if line.isEmpty { open = .none; continue }
            if let bullet = ["- ", "* "].first(where: { line.hasPrefix($0) }) {
                current!.items.append(String(line.dropFirst(bullet.count)))
                open = .item
                continue
            }
            switch open {
            case .item: current!.items[current!.items.count - 1] += " " + line
            case .paragraph: current!.summary[current!.summary.count - 1] += " " + line
            case .none: current!.summary.append(line); open = .paragraph
            }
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
