// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "FocusWindow",
    defaultLocalization: "zh-Hans",
    platforms: [
        .macOS(.v13)
    ],
    products: [
        .library(
            name: "FocusWindowCore",
            targets: ["FocusWindowCore"]
        ),
        .executable(
            name: "FocusWindow",
            targets: ["FocusWindow"]
        )
    ],
    targets: [
        .target(
            name: "FocusWindowCore",
            path: "Sources/FocusWindowCore"
        ),
        .executableTarget(
            name: "FocusWindow",
            dependencies: ["FocusWindowCore"],
            path: "Sources/FocusWindow"
        ),
        .testTarget(
            name: "FocusWindowCoreTests",
            dependencies: ["FocusWindowCore"],
            path: "Tests/FocusWindowCoreTests"
        )
    ]
)
