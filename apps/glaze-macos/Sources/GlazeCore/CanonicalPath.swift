import Foundation

/// Path comparison the way bzclient records paths: canonical (symlinks resolved), so a folder the
/// engine lists as `/private/var/...` matches the `/var/...` the user sees.
public enum CanonicalPath {
    /// `root` is `path` or an ancestor of it, on component boundaries ("/a/b" is not inside "/a/bc").
    public static func contains(root: String, path: String) -> Bool {
        if root == "/" || root == path { return true }
        return path.hasPrefix(root.hasSuffix("/") ? root : root + "/")
    }

    /// `realpath(3)`, as the engine does. (Foundation's `resolvingSymlinksInPath` maps `/private/var`
    /// back to `/var`, so it would disagree with the paths `ls` prints.)
    private static func realPath(_ path: String) -> String? {
        var buffer = [CChar](repeating: 0, count: Int(PATH_MAX))
        return realpath(path, &buffer) != nil ? String(cString: buffer) : nil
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
        var resolved = realPath(url.path) ?? url.path
        for t in tail { resolved = (resolved as NSString).appendingPathComponent(t) }
        while resolved.count > 1 && resolved.hasSuffix("/") { resolved.removeLast() }
        return resolved
    }
}
