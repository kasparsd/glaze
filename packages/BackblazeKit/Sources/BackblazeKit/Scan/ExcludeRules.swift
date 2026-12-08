import Foundation

/// Exclusion rules, mirroring the real `bzexcluderules_*.xml` predicate shape
/// (startsWith / contains / endsWith / hasFileExtension). Kept deliberately
/// simple; load from XML/JSON in a real deployment.
public struct ExcludeRule: Sendable {
    public var skipFirstCharThenStartsWith: String?
    public var contains: String?
    public var endsWith: String?
    public var fileExtension: String?

    public init(skipFirstCharThenStartsWith: String? = nil, contains: String? = nil,
                endsWith: String? = nil, fileExtension: String? = nil) {
        self.skipFirstCharThenStartsWith = skipFirstCharThenStartsWith
        self.contains = contains
        self.endsWith = endsWith
        self.fileExtension = fileExtension
    }

    func matches(_ lowerPath: String) -> Bool {
        if let s = skipFirstCharThenStartsWith, !String(lowerPath.dropFirst()).hasPrefix(s) { return false }
        if let c = contains, !lowerPath.contains(c) { return false }
        if let e = endsWith, !lowerPath.hasSuffix(e) { return false }
        if let x = fileExtension, !lowerPath.hasSuffix("." + x) { return false }
        // At least one predicate must be set for a rule to mean anything.
        return skipFirstCharThenStartsWith != nil || contains != nil || endsWith != nil || fileExtension != nil
    }
}

public struct ExcludeRuleSet: Sendable {
    public var rules: [ExcludeRule]
    public init(rules: [ExcludeRule]) { self.rules = rules }

    public func isExcluded(_ path: String) -> Bool {
        let lower = path.lowercased()
        for r in rules where r.matches(lower) { return true }
        return false
    }

    /// A few sane macOS defaults (caches, temporary and system churn that the
    /// real client also skips). Extend from the shipped XML for parity.
    public static let macDefaults = ExcludeRuleSet(rules: [
        ExcludeRule(contains: "/library/caches/"),
        ExcludeRule(contains: "/.trash/"),
        ExcludeRule(contains: "/.vscode/"),
        ExcludeRule(endsWith: ".tmp"),
        ExcludeRule(fileExtension: "vmdk"),
        ExcludeRule(contains: "/node_modules/")
    ])
}
