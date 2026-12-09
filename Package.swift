// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "Afterward",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "Afterward", targets: ["Afterward"]),
        .library(name: "AfterwardKit", targets: ["AfterwardKit"]),
    ],
    targets: [
        // Everything: the scanner, the cleanup engine, the afterward command, the SwiftUI views and their previews.
        .target(name: "AfterwardKit", path: "Sources/AfterwardKit",
                // Report data races the compiler can see. Warnings only; a new one is a reason to look, not a failed build.
                swiftSettings: [.enableUpcomingFeature("StrictConcurrency")]),
        // A one-line launcher, so the binary is still called Afterward.
        .executableTarget(name: "Afterward", dependencies: ["AfterwardKit"], path: "Sources/Afterward"),
        // Unit tests for the logic that decides what is safe to remove, and the code that removes and restores it.
        .testTarget(name: "AfterwardKitTests", dependencies: ["AfterwardKit"], path: "Tests/AfterwardKitTests"),
    ]
)
