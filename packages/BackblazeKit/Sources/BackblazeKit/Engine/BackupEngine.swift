import Darwin
import Foundation

/// The backup engine. Same wire protocol as the real client (bzff → bzcomb →
/// vault), but a fundamentally cheaper control loop:
///
///   1. EVENT-DRIVEN: FSEvents feeds a change set. No periodic full-tree walks,
///      so idle CPU ≈ 0. A one-time `reconcile()` seeds the index on first run.
///   2. DIRTY-GATE: before any read/hash, the SQLite index answers "changed?"
///      from `(inode,size,mtime,ctime)`. Unchanged files cost one indexed lookup.
///   3. PARALLEL + BOUNDED: hashing/encryption run across cores with an in-flight
///      cap and .utility QoS, so we use idle capacity but yield to the user —
///      the opposite of the real client's single-threaded SHA-1 pass.
///   4. SERVER DEDUP: /api/filecheck lets us skip content the vault already has.
///
/// Large-file partial upload (the protocol's own fixed-size chunk unit +
/// per-chunk filecheck) is sketched in `planChunks` — wire-compatible, so a
/// one-byte change in a huge file re-sends only the affected chunk.
public final class BackupEngine {
    public let client: DatacenterClient
    public let index: IndexStore
    public let paths: BZPaths
    public let excludes: ExcludeRuleSet
    public var batchSize: Int = 64
    public var hashConcurrency: Int = defaultHashConcurrency()

    private let pekPublicKey: SecKey
    private let hostHex40: String

    public init(client: DatacenterClient, index: IndexStore, paths: BZPaths,
                excludes: ExcludeRuleSet = .macDefaults) throws {
        self.client = client
        self.index = index
        self.paths = paths
        self.excludes = excludes
        let priv = try BZCrypto.loadPrivateKey(from: paths.keys.appendingPathComponent("pek_private.der"))
        guard let pub = SecKeyCopyPublicKey(priv) else { throw BZError.crypto("no PEK public key") }
        self.pekPublicKey = pub
        // derive a stable 40-hex host id for fguids
        let hg = client.identity?.hostGuid ?? "host"
        self.hostHex40 = BZCrypto.sha1Hex(Data(hg.utf8))
    }

    // MARK: ingestion — mark files dirty (from scan or from FSEvents)

    /// One-time reconcile: stat the tree, dirty-gate, enqueue changed files.
    public func reconcile(roots: [URL]) {
        let scanner = FileScanner(roots: roots, excludes: excludes)
        scanner.scan { rec in self.consider(rec) }
    }

    /// Apply the dirty-gate to one stat record; enqueue if changed.
    public func consider(_ rec: FileRecord) {
        if index.isDirty(path: rec.path, inode: rec.inode, size: rec.size, mtimeNs: rec.mtimeNs, ctimeNs: rec.ctimeNs) {
            index.upsertStat(path: rec.path, inode: rec.inode, size: rec.size,
                             mtimeNs: rec.mtimeNs, ctimeNs: rec.ctimeNs, state: "pending")
        }
    }

    /// Steady-state: start the watcher. Changed paths are stat'd + dirty-gated.
    #if os(macOS)
    public func startWatching(roots: [URL], sinceEventId: UInt64) -> FileSystemWatcher {
        let w = FileSystemWatcher(paths: roots.map { $0.path }, sinceEventId: sinceEventId) { [weak self] events in
            guard let self else { return }
            for e in events {
                if self.excludes.isExcluded(e.path) { continue }
                let url = URL(fileURLWithPath: e.path)
                if let v = try? url.resourceValues(forKeys: [.isRegularFileKey]), v.isRegularFile == true,
                   let rec = Self.quickStat(e.path) {
                    self.consider(rec)
                } else if !FileManager.default.fileExists(atPath: e.path) {
                    self.index.remove(path: e.path)   // deleted → drop from index (schedule remote delete separately)
                }
            }
        }
        w.start()
        return w
    }
    #endif

    // MARK: processing — hash, encrypt, batch, upload

    public struct ProgressReport: Sendable {
        public var considered = 0, skippedClean = 0, uploaded = 0, deduped = 0, bytesUploaded = 0
    }

    /// Drain the pending queue. Returns a progress report.
    @discardableResult
    public func processPending() async throws -> ProgressReport {
        var report = ProgressReport()
        while true {
            let batchRows = index.pending(limit: batchSize)
            if batchRows.isEmpty { break }
            report.considered += batchRows.count

            // Allocate fguids for the batch up-front (one round trip).
            let fguids = try await client.getFguids(count: batchRows.count)

            // Parallel: read + sha1 + dedup-check + encrypt → bzff. Bounded + .utility.
            let prepared = try await Parallel.map(Array(batchRows.enumerated()), limit: hashConcurrency) { pair -> PreparedFile? in
                let (i, row) = pair
                guard let data = FileManager.default.contents(atPath: row.path) else {
                    self.index.remove(path: row.path); return nil
                }
                let sha1 = BZCrypto.sha1Hex(data)

                // Server-side dedup: skip files the vault already stores.
                if (try? await self.client.fileCheckClean(sha1: sha1)) == true {
                    self.index.setHashed(path: row.path, contentSha1: sha1, fguid: fguids[i])
                    self.index.setUploaded(path: row.path)
                    return PreparedFile(deduped: true, row: row, sha1: sha1, fguid: fguids[i], bzff: Data())
                }

                // Encrypt: random AES-128 FEK/IV, seal FEK to the PEK public key.
                let fek = BZCrypto.randomBytes(16)
                let iv = BZCrypto.randomBytes(16)
                let cipher = try BZCrypto.aesEncrypt(data, key: fek, iv: iv)
                let sealed = try BZCrypto.sealFEK(fek, with: self.pekPublicKey)
                let bzff = Bzff(origSize: UInt64(data.count), iv: iv, sealedFEK: sealed, cipher: cipher).encode()
                let fguid = Bzcomb.makeFguid(hostHex40: self.hostHex40, fileSha1Hex40: sha1)
                self.index.setHashed(path: row.path, contentSha1: sha1, fguid: fguid)
                return PreparedFile(deduped: false, row: row, sha1: sha1, fguid: fguid, bzff: bzff)
            }

            // Bundle the non-deduped bzffs into one bzcomb and upload.
            let toUpload = prepared.compactMap { $0 }.filter { !$0.deduped }
            report.deduped += prepared.compactMap { $0 }.filter { $0.deduped }.count

            if !toUpload.isEmpty {
                let comb = Bzcomb(entries: toUpload.map { .init(fguid: $0.fguid, bzff: $0.bzff) }).encode()
                let resp = try await client.uploadToVault(comb)
                guard resp.result == "success" else { throw BZError.api("vault upload failed") }
                for p in toUpload {
                    index.setUploaded(path: p.row.path)
                    report.uploaded += 1
                    report.bytesUploaded += p.bzff.count
                }
            }
        }
        return report
    }

    // MARK: helpers

    private struct PreparedFile { let deduped: Bool; let row: IndexStore.FileRow; let sha1: String; let fguid: String; let bzff: Data }

    static func quickStat(_ path: String) -> FileRecord? {
        var st = Darwin.stat()
        guard path.withCString({ Darwin.fstatat(AT_FDCWD, $0, &st, 0) }) == 0 else { return nil }
        let mtime = Int64(st.st_mtimespec.tv_sec) * 1_000_000_000 + Int64(st.st_mtimespec.tv_nsec)
        let ctime = Int64(st.st_ctimespec.tv_sec) * 1_000_000_000 + Int64(st.st_ctimespec.tv_nsec)
        return FileRecord(path: path, inode: UInt64(st.st_ino), size: UInt64(st.st_size), mtimeNs: mtime, ctimeNs: ctime)
    }

    /// Plan fixed-size chunks for a large file (wire-compatible with the
    /// protocol's bz_todo_for_chunks unit). Each chunk is hashed + filecheck'd
    /// independently so only changed regions re-upload. Hooked up per deployment.
    public static func planChunks(fileSize: UInt64, chunkSize: UInt64 = 30 * 1024 * 1024) -> Int {
        Int((fileSize + chunkSize - 1) / max(1, chunkSize))
    }
}
