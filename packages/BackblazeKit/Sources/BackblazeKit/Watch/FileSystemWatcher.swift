// FSEvents is a macOS API (iOS has no equivalent for arbitrary directory trees).
#if os(macOS)
import Foundation
import CoreServices

/// Event-driven change detection via FSEvents. The real client leans on
/// `bzfilelist` doing periodic full-tree walks (the main source of the
/// "Backblaze is pegging my CPU / fans are spinning" reports). Here we let the
/// kernel tell us what changed: idle CPU is ~0, and we only ever touch paths
/// that actually moved.
///
/// FSEvents also persists an event id, so after a restart we replay only what
/// changed while we were gone — no cold full rescan.
public final class FileSystemWatcher {
    public struct Event: Sendable { public let path: String; public let flags: UInt32 }

    private let paths: [String]
    private let latency: CFTimeInterval
    private let onBatch: ([Event]) -> Void
    private var stream: FSEventStreamRef?
    private let queue = DispatchQueue(label: "bz.fswatch", qos: .utility)   // low priority: yield to the user
    public private(set) var lastEventId: FSEventStreamEventId

    public init(paths: [String], sinceEventId: FSEventStreamEventId = FSEventStreamEventId(kFSEventStreamEventIdSinceNow),
                latency: CFTimeInterval = 1.0, onBatch: @escaping ([Event]) -> Void) {
        self.paths = paths
        self.latency = latency
        self.onBatch = onBatch
        self.lastEventId = sinceEventId
    }

    public func start() {
        var ctx = FSEventStreamContext(version: 0,
                                       info: Unmanaged.passUnretained(self).toOpaque(),
                                       retain: nil, release: nil, copyDescription: nil)
        let flags = UInt32(kFSEventStreamCreateFlagFileEvents
                           | kFSEventStreamCreateFlagNoDefer
                           | kFSEventStreamCreateFlagWatchRoot
                           | kFSEventStreamCreateFlagUseExtendedData)
        stream = FSEventStreamCreate(kCFAllocatorDefault, Self.callback, &ctx,
                                     paths as CFArray, lastEventId, latency, flags)
        guard let stream else { return }
        FSEventStreamSetDispatchQueue(stream, queue)
        FSEventStreamStart(stream)
    }

    public func stop() {
        guard let stream else { return }
        FSEventStreamStop(stream)
        FSEventStreamInvalidate(stream)
        FSEventStreamRelease(stream)
        self.stream = nil
    }

    /// C trampoline → Swift. Coalesces a batch of changed paths and hands them up.
    private static let callback: FSEventStreamCallback = { _, info, count, eventPaths, flags, ids in
        guard let info else { return }
        let me = Unmanaged<FileSystemWatcher>.fromOpaque(info).takeUnretainedValue()
        let cfPaths = Unmanaged<CFArray>.fromOpaque(eventPaths).takeUnretainedValue() as NSArray
        var batch: [Event] = []
        batch.reserveCapacity(count)
        for i in 0..<count {
            // With UseExtendedData each entry is a dict; fall back to plain string.
            var p = ""
            if let dict = cfPaths[i] as? NSDictionary,
               let path = dict[kFSEventStreamEventExtendedDataPathKey] as? String {
                p = path
            } else if let path = cfPaths[i] as? String {
                p = path
            }
            batch.append(Event(path: p, flags: flags[i]))
            me.lastEventId = ids[i]
        }
        if !batch.isEmpty { me.onBatch(batch) }
    }
}
#endif
