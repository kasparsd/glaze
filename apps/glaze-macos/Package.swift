// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "Glaze",
    platforms: [.macOS(.v13)],
    products: [
        .executable(name: "Glaze", targets: ["Glaze"]),
        .library(name: "GlazeCore", targets: ["GlazeCore"]),
        .library(name: "GlazeUI", targets: ["GlazeUI"]),
    ],
    dependencies: [
        // App updates outside the App Store (docs/approach/app-updates.md). Only `GlazeUpdater`
        // links it; the snapshot renderer and the tests don't.
        .package(url: "https://github.com/sparkle-project/Sparkle", from: "2.10.1"),
    ],
    targets: [
        .target(name: "GlazeCore"),
        .target(name: "GlazeUI", dependencies: ["GlazeCore"]),
        .target(name: "GlazeUpdater", dependencies: ["GlazeCore", .product(name: "Sparkle", package: "Sparkle")]),
        .executableTarget(name: "Glaze", dependencies: ["GlazeCore", "GlazeUI", "GlazeUpdater"]),
        .executableTarget(name: "GlazeSnapshot", dependencies: ["GlazeCore", "GlazeUI"]),
        .testTarget(name: "GlazeCoreTests", dependencies: ["GlazeCore", "GlazeUI"]),
    ]
)
