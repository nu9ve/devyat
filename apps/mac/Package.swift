// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Devyat",
    platforms: [.macOS(.v15)],
    products: [
        .executable(name: "devyat", targets: ["Devyat"]),
        .executable(name: "devyat-session", targets: ["DevyatSession"])
    ],
    dependencies: [
        // Copia fijada de nu9ve/core (vendor/nu9ve-core.paths); no se edita.
        .package(path: "../../vendor/nu9ve-core/swift")
    ],
    targets: [
        // Scenes as data, their state and layout, the Metal compositor and the live sources. Knows no
        // app: provisional here until it moves to nu9ve/core (design §5).
        .target(name: "Nu9veScene"),
        .target(name: "DevyatCore", dependencies: [
            "Nu9veScene",
            .product(name: "Nu9veAgentLink", package: "swift"),
            .product(name: "Nu9veCommands", package: "swift"),
            .product(name: "Nu9veEngine", package: "swift"),
            .product(name: "Nu9veItems", package: "swift"),
            .product(name: "Nu9veJSON", package: "swift"),
            .product(name: "Nu9veLights", package: "swift"),
            .product(name: "Nu9veMIDI", package: "swift"),
            .product(name: "Nu9veNotify", package: "swift"),
            .product(name: "Nu9veRegistry", package: "swift"),
            .product(name: "Nu9veRecording", package: "swift"),
            .product(name: "Nu9veSettings", package: "swift"),
            .product(name: "Nu9veSound", package: "swift"),
            .product(name: "Nu9veTheme", package: "swift"),
            .product(name: "Nu9veTranscript", package: "swift")
        ]),
        .target(name: "DevyatCapture", dependencies: [
            "DevyatCore",
            .product(name: "Nu9veSpeech", package: "swift"),
            .product(name: "Nu9veTranscript", package: "swift")
        ]),
        .executableTarget(name: "Devyat", dependencies: [
            "DevyatCore", "DevyatCapture", "Nu9veScene",
            .product(name: "Nu9veControls", package: "swift"),
            .product(name: "Nu9veFormat", package: "swift"),
            .product(name: "Nu9veAccount", package: "swift"),
            .product(name: "Nu9veAgentOffer", package: "swift"),
            .product(name: "Nu9veJSON", package: "swift"),
            .product(name: "Nu9veLights", package: "swift"),
            .product(name: "Nu9veMIDI", package: "swift"),
            .product(name: "Nu9veNotify", package: "swift"),
            .product(name: "Nu9veRecording", package: "swift"),
            .product(name: "Nu9veRegistry", package: "swift"),
            .product(name: "Nu9veSettings", package: "swift"),
            .product(name: "Nu9veSound", package: "swift"),
            .product(name: "Nu9veSoundUI", package: "swift"),
            .product(name: "Nu9veSpeech", package: "swift"),
            .product(name: "Nu9veStage", package: "swift"),
            .product(name: "Nu9veSurface", package: "swift"),
            .product(name: "NuMacShell", package: "swift"),
            .product(name: "Nu9veUpdates", package: "swift"),
            .product(name: "Nu9vePeriod", package: "swift"),
            .product(name: "Nu9veTheme", package: "swift")
        ]),
        .executableTarget(name: "DevyatSession", dependencies: [
            "DevyatCore", "DevyatCapture", .product(name: "Nu9veEngine", package: "swift"),
        ]),
        .testTarget(name: "DevyatCoreTests", dependencies: [
            "DevyatCore", "Nu9veScene",
            .product(name: "Nu9veCommands", package: "swift"),
            .product(name: "Nu9veItems", package: "swift"),
            .product(name: "Nu9veJSON", package: "swift"),
            .product(name: "Nu9veLights", package: "swift"),
            .product(name: "Nu9veLightsTesting", package: "swift"),
            .product(name: "Nu9veRegistry", package: "swift"),
            .product(name: "Nu9veMIDI", package: "swift"),
            .product(name: "Nu9veNotify", package: "swift"),
            .product(name: "Nu9veSettings", package: "swift"),
            .product(name: "Nu9veSound", package: "swift"),
            .product(name: "Nu9veTheme", package: "swift"),
            .product(name: "Nu9veTranscript", package: "swift")
        ]),
        .testTarget(name: "Nu9veSceneTests", dependencies: ["Nu9veScene"]),
        .testTarget(name: "DevyatCaptureTests", dependencies: [
            "DevyatCapture", "DevyatCore",
            .product(name: "Nu9veItems", package: "swift"),
            .product(name: "Nu9veJSON", package: "swift"),
            .product(name: "Nu9veSpeech", package: "swift"),
            .product(name: "Nu9veTranscript", package: "swift")
        ]),
        .testTarget(name: "DevyatAppTests", dependencies: [
            "Devyat", "DevyatCore", "Nu9veScene",
            .product(name: "Nu9veUpdates", package: "swift"),
            .product(name: "Nu9veControls", package: "swift"),
            .product(name: "Nu9veFormat", package: "swift"),
            .product(name: "Nu9veAgentOffer", package: "swift"),
            .product(name: "Nu9veMIDI", package: "swift"),
            .product(name: "Nu9veSound", package: "swift"),
            .product(name: "Nu9veSoundUI", package: "swift"),
            .product(name: "Nu9veStage", package: "swift"),
            .product(name: "Nu9veTheme", package: "swift"),
            .product(name: "Nu9veSurface", package: "swift"),
            .product(name: "Nu9veSurfaceTesting", package: "swift")
        ])
    ]
)
