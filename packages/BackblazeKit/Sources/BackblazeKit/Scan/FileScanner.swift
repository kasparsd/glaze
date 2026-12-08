import Darwin
import Foundation

/// A FileRecord is the cheap stat snapshot used for the dirty-gate.
public struct FileRecord: Sendable {
    public let path: String
    public let inode: UInt64
    public let size: UInt64
    public let mtimeNs: Int64
    public let ctimeNs: Int64
}

/// One-time reconcile scan. Unlike the real client, this does NOT run on a
/// timer — it runs only on first setup or on an explicit `reconcile`, to seed
/// the index. Steady-state change detection is entirely FSEvents-driven.
///
/// The walk itself is lazy/streaming (enumerator) and only `stat`s files — it
/// never reads or hashes content. Hashing is decided later by the dirty-gate.
public struct FileScanner {
    public let roots: [URL]
    public let excludes: ExcludeRuleSet

    public init(roots: [URL], excludes: ExcludeRuleSet = .macDefaults) {
        self.roots = roots
        self.excludes = excludes
    }

    /// Stream records to `onFile` so memory stays flat on huge trees.
    public func scan(onFile: (FileRecord) -> Void) {
        let fm = FileManager.default
        let keys: [URLResourceKey] = [.isRegularFileKey, .fileSizeKey, .contentModificationDateKey,
                                      .attributeModificationDateKey, .fileResourceIdentifierKey]
        for root in roots {
            guard let en = fm.enumerator(at: root, includingPropertiesForKeys: keys,
                                         options: [.skipsHiddenFiles], errorHandler: { _, _ in true }) else { continue }
            for case let url as URL in en {
                let p = url.path
                if excludes.isExcluded(p) { if isDir(url) { en.skipDescendants() }; continue }
                guard let rec = stat(url: url, path: p) else { continue }
                onFile(rec)
            }
        }
    }

    private func isDir(_ url: URL) -> Bool {
        (try? url.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory ?? false
    }

    private func stat(url: URL, path: String) -> FileRecord? {
        guard let v = try? url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey,
                                                        .contentModificationDateKey, .attributeModificationDateKey]),
              v.isRegularFile == true else { return nil }
        // inode via stat(2) for a stable identity across renames.
        var st = Darwin.stat()
        let ino = (path.withCString { Darwin.fstatat(AT_FDCWD, $0, &st, 0) } == 0) ? UInt64(st.st_ino) : 0
        let mtime = Int64((v.contentModificationDate ?? .distantPast).timeIntervalSince1970 * 1_000_000_000)
        let ctime = Int64((v.attributeModificationDate ?? .distantPast).timeIntervalSince1970 * 1_000_000_000)
        return FileRecord(path: path, inode: ino, size: UInt64(v.fileSize ?? 0), mtimeNs: mtime, ctimeNs: ctime)
    }
}
