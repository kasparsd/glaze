import Foundation

/// Which backup does a file belong to? `bzclient restore` uses the `default` profile unless told
/// otherwise, and setup names the backup after the computer, so the app must say.
public enum RestorePlanner {
    public enum Plan: Equatable {
        /// Exactly one best match: restore from it.
        case backup(String)
        /// None of the backups' folders contain the path, or two match equally well: ask.
        case ask(candidates: [String])
        /// No registered backup can restore (none at all, or only Backblaze uploads).
        case unavailable
    }

    /// Longest-prefix match of `path` against each backup's sources, on canonical paths.
    /// Backblaze uploads are skipped: restoring them isn't verified yet.
    public static func plan(path: String, backups: [BackupStatus]) -> Plan {
        let candidates = backups.filter { $0.isRegistered && !$0.isBackblaze }
        if candidates.isEmpty { return .unavailable }
        let target = canonical(path)
        var best: [(name: String, depth: Int)] = []
        for b in candidates {
            let depth = b.sources.compactMap { src -> Int? in
                let s = canonical(src)
                return contains(root: s, path: target) ? s.count : nil
            }.max()
            if let depth { best.append((b.name, depth)) }
        }
        guard let top = best.map(\.depth).max() else { return .ask(candidates: candidates.map(\.name)) }
        let winners = best.filter { $0.depth == top }.map(\.name)
        return winners.count == 1 ? .backup(winners[0]) : .ask(candidates: winners)
    }

    /// `root` is `path` or an ancestor of it, on component boundaries ("/a/b" is not inside "/a/bc").
    static func contains(root: String, path: String) -> Bool {
        if root == "/" || root == path { return true }
        return path.hasPrefix(root.hasSuffix("/") ? root : root + "/")
    }

    /// Like bzclient's `realpath`: symlinks resolved (`/var` -> `/private/var`), and for a file
    /// that no longer exists, the deepest existing ancestor is resolved and the rest appended.
    public static func canonical(_ path: String) -> String {
        let fm = FileManager.default
        var url = URL(fileURLWithPath: path).standardizedFileURL
        var tail: [String] = []
        while !fm.fileExists(atPath: url.path), url.path != "/" {
            tail.insert(url.lastPathComponent, at: 0)
            url = url.deletingLastPathComponent()
        }
        var resolved = url.resolvingSymlinksInPath().path
        for t in tail { resolved = (resolved as NSString).appendingPathComponent(t) }
        while resolved.count > 1 && resolved.hasSuffix("/") { resolved.removeLast() }
        return resolved
    }
}
