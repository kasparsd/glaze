import Foundation

/// Full Disk Access, as the setup page asks for it. macOS has no API that requests it: Glaze opens
/// System Settings, explains the steps for this Mac's macOS, and polls `bzclient access --json`
/// until the grant shows up. Design and sources: docs/notes/2026-12-12-full-disk-access-onboarding.md.
public enum FullDiskAccess {
    /// How System Settings grants it.
    public enum Flow: Equatable {
        /// macOS 13 to 27.2: the link opens the Full Disk Access list; one switch, or + to add Glaze.
        case classic
        /// macOS 27.3 and later: the link stops at Privacy & Security, + lists the apps asking, then
        /// a choice between chosen folders (the default) and Bypass System Protections.
        case chooseOrBypass

        public static var current: Flow {
            ProcessInfo.processInfo.isOperatingSystemAtLeast(OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0))
                ? .chooseOrBypass : .classic
        }
    }

    /// One protected place and whether the engine can read it.
    public struct Place: Equatable, Decodable, Identifiable {
        public var id: String
        public var name: String
        public var path: String
        /// `true` readable, `false` refused, `nil` not on this Mac.
        public var readable: Bool?

        public init(id: String, name: String, path: String, readable: Bool?) {
            self.id = id; self.name = name; self.path = path; self.readable = readable
        }

        /// SF Symbol for the place.
        public var symbolName: String {
            switch id {
            case "mail": return "envelope"
            case "messages": return "message"
            case "safari": return "safari"
            case "photos": return "photo.on.rectangle"
            default: return "folder"
            }
        }
    }

    /// `bzclient access --json` (schema in apps/bzclient/README.md).
    public struct Report: Equatable, Decodable {
        public var fullDiskAccess: Bool?
        public var places: [Place]

        enum CodingKeys: String, CodingKey { case fullDiskAccess = "full_disk_access", places }

        public init(fullDiskAccess: Bool?, places: [Place]) {
            self.fullDiskAccess = fullDiskAccess; self.places = places
        }

        public static func parse(_ json: String) -> Report? {
            try? JSONDecoder().decode(Report.self, from: Data(json.utf8))
        }

        public var refused: [Place] { places.filter { $0.readable == false } }
        public var readable: [Place] { places.filter { $0.readable == true } }
        /// Every place that exists can be read (or the engine says so).
        public var isGranted: Bool { fullDiskAccess == true || (fullDiskAccess == nil && refused.isEmpty) }
        /// Some places open and some refused: on 27.3, chosen folders instead of everything.
        public var isPartial: Bool { !refused.isEmpty && !readable.isEmpty }

        /// Refused places inside `folders`: only those matter for what the person chose to back up.
        public func refused(within folders: [String]) -> [Place] {
            refused.filter { place in
                folders.contains { f in
                    let folder = f.hasSuffix("/") ? String(f.dropLast()) : f
                    return place.path == folder || place.path.hasPrefix(folder + "/")
                }
            }
        }
    }

    public static let arguments = ["access", "--json"]
    public static let restartArguments = ["service", "restart"]
}
