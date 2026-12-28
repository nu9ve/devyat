import Foundation
import Testing
@testable import StalkerCore

@Test func optionalDiscoveryNeverAuthorizesUnknownCapability() throws {
    func report(_ available: Bool, _ capability: String) -> Data {
        Data("{\"ok\":true,\"data\":{\"stalker\":{\"available\":\(available),\"capabilities\":[\"\(capability)\"]},\"clipper\":{\"available\":false}}}".utf8)
    }
    #expect(try ArchivedSessions.parseCapabilities(report(true, CoordinatedRetitle.capability)).canRetitle)
    #expect(try !ArchivedSessions.parseCapabilities(report(false, CoordinatedRetitle.capability)).canRetitle)
    #expect(try !ArchivedSessions.parseCapabilities(report(true, "stalker-coordinated-retitle/99")).canRetitle)
    #expect(throws: (any Error).self) { try ArchivedSessions.parseCapabilities(Data("{\"ok\":false}".utf8)) }
    #expect(throws: (any Error).self) { try ArchivedSessions.parseCapabilities(Data("{}".utf8)) }
}

@Test func absentCoordinatorOnlyFailsExplicitIntegration() async throws {
    await #expect(throws: (any Error).self) {
        try await ArchivedSessions.capabilities(script: "/nonexistent-stalker-fixture/nu9ve.py")
    }
    // Local naming and manifest validation have no discovery dependency.
    let manifest = SessionManifest(preset: RecordingPreset(), screens: [ScreenTarget(label: "fixture", width: 64, height: 64, geometry: ScreenGeometry(displayUUID: nil, x: 0, y: 0, width: 64, height: 64, pointPixelScale: 1))], source: "fixture")
    try manifest.validate()
}
