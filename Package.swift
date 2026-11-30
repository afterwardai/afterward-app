// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "Glean",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "Glean", targets: ["Glean"]),
        .library(name: "GleanKit", targets: ["GleanKit"]),
    ],
    targets: [
        // Everything: the scanner, the cleanup engine, the glean command, the SwiftUI views and their previews.
        .target(name: "GleanKit", path: "Sources/GleanKit",
                // Report data races the compiler can see. Warnings only; a new one is a reason to look, not a failed build.
                swiftSettings: [.enableUpcomingFeature("StrictConcurrency")]),
        // A one-line launcher, so the binary is still called Glean.
        .executableTarget(name: "Glean", dependencies: ["GleanKit"], path: "Sources/Glean"),
        // Unit tests for the logic that decides what is safe to remove, and the code that removes and restores it.
        .testTarget(name: "GleanKitTests", dependencies: ["GleanKit"], path: "Tests/GleanKitTests"),
    ]
)
