// swift-tools-version:5.9
import PackageDescription

// bzclient (Swift) — macOS command-line client over BackblazeKit.
let package = Package(
    name: "bzclient-swift",
    platforms: [.macOS(.v13)],
    dependencies: [
        .package(path: "../../packages/BackblazeKit"),
    ],
    targets: [
        .executableTarget(
            name: "bzclient",
            dependencies: [.product(name: "BackblazeKit", package: "BackblazeKit")]
        ),
    ]
)
