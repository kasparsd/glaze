import Foundation

/// Bounded-concurrency task pool. The real client runs a fixed pool of transmit
/// threads; we use structured concurrency with an explicit in-flight cap so we
/// saturate cores for hashing/encryption WITHOUT thundering-herd'ing the disk,
/// the network, or the user's machine. Backpressure is built in: a new unit
/// starts only when one finishes.
public enum Parallel {
    /// Process `items` with at most `limit` running at once. Results are returned
    /// in completion order (order-independent work: hashing, encrypting, uploading).
    public static func map<T: Sendable, R: Sendable>(
        _ items: [T],
        limit: Int,
        priority: TaskPriority = .utility,
        _ body: @escaping @Sendable (T) async throws -> R
    ) async rethrows -> [R] {
        guard !items.isEmpty else { return [] }
        let cap = max(1, limit)
        return try await withThrowingTaskGroup(of: R.self) { group in
            var results: [R] = []
            results.reserveCapacity(items.count)
            var i = 0
            // prime the pool
            while i < cap && i < items.count {
                let item = items[i]
                group.addTask(priority: priority) { try await body(item) }
                i += 1
            }
            // as each finishes, admit the next (backpressure)
            while let r = try await group.next() {
                results.append(r)
                if i < items.count {
                    let item = items[i]
                    group.addTask(priority: priority) { try await body(item) }
                    i += 1
                }
            }
            return results
        }
    }
}

/// Recommended default: leave one core for the user; never use more than the
/// machine has. The real client's single-threaded SHA-1 pass is the thing this
/// replaces.
public func defaultHashConcurrency() -> Int {
    max(1, ProcessInfo.processInfo.activeProcessorCount - 1)
}
