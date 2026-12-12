import Foundation

/// Adding picked folders to a backup's list: nothing is listed twice over, and a folder the engine
/// would skip whole is refused with a reason rather than accepted and never uploaded.
public struct FolderSelection: Equatable, Sendable {
    public var folders: [String]
    /// What was left out or merged, to show the person.
    public var notes: [String]

    public static func add(_ picked: [String], to existing: [String], skipped: Set<String> = []) -> FolderSelection {
        var folders = existing
        var notes: [String] = []
        for path in picked {
            if skipped.contains(path) { notes.append(Strings.folderSkipped(path)); continue }
            let real = CanonicalPath.canonical(path)
            if folders.contains(where: { CanonicalPath.canonical($0) == real }) { continue }
            if let outer = folders.first(where: { covers($0, real) }) {
                notes.append(Strings.folderCovered(path, by: outer)); continue
            }
            for inner in folders where covers(path, CanonicalPath.canonical(inner)) {
                notes.append(Strings.folderCovered(inner, by: path))
            }
            folders.removeAll { covers(path, CanonicalPath.canonical($0)) }
            folders.append(path)
        }
        return FolderSelection(folders: folders, notes: notes)
    }

    /// `outer` holds `inner` on the same volume. A drive under /Volumes is never folded into a
    /// folder above it: the scan may not reach it from there.
    private static func covers(_ outer: String, _ inner: String) -> Bool {
        let root = CanonicalPath.canonical(outer)
        return volume(root) == volume(inner) && CanonicalPath.contains(root: root, path: inner)
    }

    private static func volume(_ path: String) -> String {
        let parts = path.split(separator: "/")
        return parts.count > 1 && parts[0] == "Volumes" ? String(parts[1]) : ""
    }

    /// The folders the engine says it would skip whole. An engine that can't say skips nothing
    /// here; the scan still applies its rules.
    public static func skipped(_ paths: [String], backup: String, runner: CommandRunning) async -> Set<String> {
        struct Reply: Decodable { let skipped: [String] }
        guard !paths.isEmpty,
              let r = try? await runner.run(["--profile", backup, "sources", "check", "--json"] + paths),
              r.succeeded,
              let line = r.stdout.split(separator: "\n").last,
              let reply = try? JSONDecoder().decode(Reply.self, from: Data(line.utf8))
        else { return [] }
        return Set(reply.skipped)
    }
}
