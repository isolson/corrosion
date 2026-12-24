// swift-tools-version: 6.2
import PackageDescription

// One package for every Apple platform. `swift build` on a Mac with the Command
// Line Tools compiles the kit, the SwiftUI screens and the macOS app; the tvOS
// and iOS app targets in project.yml share the same sources through Xcode.
let package = Package(
    name: "Corrosion",
    platforms: [.macOS(.v26), .iOS(.v26), .tvOS(.v26)],
    products: [
        .library(name: "CorrosionKit", targets: ["CorrosionKit"]),
        .library(name: "CorrosionUI", targets: ["CorrosionUI"]),
    ],
    targets: [
        .target(name: "CorrosionKit"),
        .target(name: "CorrosionUI", dependencies: ["CorrosionKit"], resources: [.process("Resources")]),
        .executableTarget(name: "CorrosionMac", dependencies: ["CorrosionUI"], path: "Apps", exclude: ["iOS", "tvOS", "TopShelf", "Widget", "macOS/Assets.xcassets", "Shared/PrivacyInfo.xcprivacy"], sources: ["macOS", "Shared"]),
        .testTarget(name: "CorrosionKitTests", dependencies: ["CorrosionKit"]),
        .testTarget(name: "CorrosionUITests", dependencies: ["CorrosionUI", "CorrosionKit"]),
        .testTarget(name: "CorrosionE2ETests", dependencies: ["CorrosionUI", "CorrosionKit"]),
    ],
    swiftLanguageModes: [.v6]
)
