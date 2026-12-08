// swift-tools-version:5.9
import PackageDescription

// BackblazeKit — the Backblaze personal-backup protocol + low-CPU engine for Apple platforms.
// Consumed by apps/bzclient-swift (macOS CLI) and by native macOS/iOS apps.
// No third-party dependencies: crypto comes from the system (CommonCrypto / Security / CryptoKit).
let package = Package(
    name: "BackblazeKit",
    platforms: [
        .macOS(.v13),
        .iOS(.v16),   // protocol, crypto, index, engine; file watching (FSEvents) is macOS-only
    ],
    products: [
        .library(name: "BackblazeKit", targets: ["BackblazeKit"]),
    ],
    targets: [
        .target(name: "BackblazeKit"),
        .testTarget(name: "BackblazeKitTests", dependencies: ["BackblazeKit"]),
    ]
)
