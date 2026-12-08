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
    targets: [
        .target(name: "GlazeCore"),
        .target(name: "GlazeUI", dependencies: ["GlazeCore"]),
        .executableTarget(name: "Glaze", dependencies: ["GlazeCore", "GlazeUI"]),
        .executableTarget(name: "GlazeSnapshot", dependencies: ["GlazeCore", "GlazeUI"]),
        .testTarget(name: "GlazeCoreTests", dependencies: ["GlazeCore"]),
    ]
)
