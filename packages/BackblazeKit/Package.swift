// swift-tools-version:5.9
import PackageDescription

// BackblazeKit — the Backblaze personal-backup protocol (wire format, crypto, API) for Apple
// platforms, checked against the shared conformance vectors. The backup engine is Rust
// (packages/bzengine); Apple apps get it through bindings (docs/approach/one-engine.md).
// No third-party dependencies: crypto comes from the system (CommonCrypto / Security / CryptoKit).
let package = Package(
    name: "BackblazeKit",
    platforms: [
        .macOS(.v13),
        .iOS(.v16),   // protocol and crypto
    ],
    products: [
        .library(name: "BackblazeKit", targets: ["BackblazeKit"]),
    ],
    targets: [
        .target(name: "BackblazeKit"),
        .testTarget(name: "BackblazeKitTests", dependencies: ["BackblazeKit"]),
    ]
)
