// swift-tools-version: 6.0
import PackageDescription

// Build with scripts/build-macos.sh, which compiles the Rust engine first and
// wraps the result in Found.app.
let package = Package(
    name: "Found",
    platforms: [.macOS(.v14)],
    targets: [
        .systemLibrary(name: "CFound", path: "CFound"),
        .executableTarget(
            name: "Found",
            dependencies: ["CFound"],
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [.unsafeFlags(["-L../target/release"])]
        ),
    ]
)
