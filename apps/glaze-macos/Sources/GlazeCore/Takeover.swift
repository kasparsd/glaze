import Foundation

/// Taking over from the Backblaze app installed on this Mac: `bzclient inherit`. It carries on
/// the same computer's backup, with no sign-in and nothing sent. `--dry-run` only reads.
public enum Takeover {
    /// What the read-only check found.
    public struct Findings: Equatable {
        /// Files the Backblaze app's log lists as uploaded and not deleted since.
        public var inLog: Int
        /// Of those, unchanged on this disk: Glaze won't send them again.
        public var unchanged: Int
        public var unchangedBytes: Int64
        /// Changed since the Backblaze app uploaded them.
        public var changed: Int
        public var changedBytes: Int64

        public init(inLog: Int, unchanged: Int, unchangedBytes: Int64, changed: Int, changedBytes: Int64) {
            self.inLog = inLog; self.unchanged = unchanged; self.unchangedBytes = unchangedBytes
            self.changed = changed; self.changedBytes = changedBytes
        }

        /// The `inherit --dry-run --json` report (schema in apps/bzclient/README.md).
        public static func parse(_ json: String) -> Findings? {
            struct Counted: Decodable { let count: Int; let bytes: Int64 }
            struct Report: Decodable {
                struct Paths: Decodable { let live: Int }
                struct Disk: Decodable { let would_import: Counted; let would_upload: Counted }
                let kind: String
                let paths: Paths
                let disk: Disk
            }
            guard let r = try? JSONDecoder().decode(Report.self, from: Data(json.utf8)),
                  r.kind == "inherit-dry-run" else { return nil }
            return Findings(inLog: r.paths.live,
                            unchanged: r.disk.would_import.count, unchangedBytes: r.disk.would_import.bytes,
                            changed: r.disk.would_upload.count, changedBytes: r.disk.would_upload.bytes)
        }
    }

    public struct Problem: Equatable {
        public var message: String
        /// macOS wouldn't let Glaze read the Backblaze app's files.
        public var needsFullDiskAccess: Bool

        public init(_ message: String, needsFullDiskAccess: Bool = false) {
            self.message = message; self.needsFullDiskAccess = needsFullDiskAccess
        }

        /// The engine's refusal or error in words for the person. Anything unrecognised is shown
        /// as the engine said it: guessing could send someone the wrong way.
        public static func from(_ stderr: String) -> Problem {
            let text = stderr.trimmingCharacters(in: .whitespacesAndNewlines)
            if text.localizedCaseInsensitiveContains("permission denied") {
                return Problem(Strings.takeoverNoAccess, needsFullDiskAccess: true)
            }
            if text.contains("official Backblaze client is running") { return Problem(Strings.takeoverStillRunning) }
            if text.contains("no such directory") || text.contains("not a Backblaze bzdata folder") {
                return Problem(Strings.takeoverNotFound)
            }
            if text.contains("nothing to inherit") { return Problem(Strings.takeoverNothingThere) }
            return Problem(text.isEmpty ? Strings.takeoverFailed : text)
        }
    }

    public static func checkArguments(backup: String) -> [String] {
        ["--profile", backup, "inherit", "--dry-run", "--json"]
    }

    public static func applyArguments(backup: String) -> [String] {
        ["--profile", backup, "inherit", "--json"]
    }
}
