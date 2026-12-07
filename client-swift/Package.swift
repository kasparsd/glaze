// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "BackblazeClient",
    platforms: [
        .macOS(.v13)   // CommonCrypto + Security + CryptoKit; a daemon-style tool
    ],
    products: [
        .library(name: "BackblazeKit", targets: ["BackblazeKit"]),
        .executable(name: "bzclient", targets: ["bzclient"])
    ],
    targets: [
        .target(
            name: "BackblazeKit"
            // No third-party dependencies: crypto comes from the system
            // (CommonCrypto / Security / CryptoKit).
        ),
        .executableTarget(
            name: "bzclient",
            dependencies: ["BackblazeKit"]
        ),
        .testTarget(
            name: "BackblazeKitTests",
            dependencies: ["BackblazeKit"]
        )
    ]
)
