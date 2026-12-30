import Foundation
import Testing
@testable import DevyatCore

@Suite("El panel, una cosa a la vez")
struct PanelFaceTests {
    @Test func theRecordingWinsThenTheSessionThenThePermission() {
        #expect(PanelFace(busy: true, screenPermission: true, unseenSession: true) == .recording)
        #expect(PanelFace(busy: true, screenPermission: false, unseenSession: false) == .recording)
        #expect(PanelFace(busy: false, screenPermission: false, unseenSession: true) == .saved)
        #expect(PanelFace(busy: false, screenPermission: false, unseenSession: false) == .setup)
        #expect(PanelFace(busy: false, screenPermission: true, unseenSession: false) == .ready)
    }

    @Test func whatIsMissingIsKnownBeforeTheCountdown() {
        var preset = RecordingPreset()
        preset.microphoneEnabled = false
        #expect(preset.obstacle(screen: false, microphone: true, connected: []) == .screenPermission)
        #expect(preset.obstacle(screen: true, microphone: false, connected: nil) == nil, "sin voz, el micrófono no estorba")
        preset.captureMode = .window
        #expect(preset.obstacle(screen: true, microphone: true, connected: nil) == .sourceMissing)
        preset.windowApplicationBundleID = "demo"; preset.windowTitle = "Lección"
        #expect(preset.obstacle(screen: true, microphone: true, connected: nil) == nil)
        preset.microphoneEnabled = true
        #expect(preset.obstacle(screen: true, microphone: false, connected: nil) == .microphonePermission)
        #expect(preset.obstacle(screen: true, microphone: nil, connected: nil) == nil, "macOS todavía va a preguntar")
        preset.microphoneDeviceID = "usb"
        #expect(preset.obstacle(screen: true, microphone: true, connected: ["interno"]) == .microphoneMissing)
        #expect(preset.obstacle(screen: true, microphone: true, connected: ["interno", "usb"]) == nil)
    }

    @Test func onlyWhatCanBeFixedHasAnObstacle() {
        #expect(RecorderError.blocked(.microphoneMissing, "x").obstacle == .microphoneMissing)
        #expect(RecorderError.blocked(.microphoneMissing, "x").errorDescription == "x")
        #expect(RecorderError.storage("x").obstacle == nil)
    }

    @Test func theKeysAreSaidOnlyWhenTheyAreWritten() {
        var preset = RecordingPreset()
        preset.input.keyboard = .off; preset.input.clicks = false; preset.input.scroll = false
        preset.input.cursor = false; preset.input.clipboard = .off
        #expect(preset.inputSummary == nil)
        preset.input.keyboard = .all; preset.input.clicks = true
        #expect(preset.inputSummary == "Teclas y texto y clics")
    }

    @Test func roomGoesToHoursWhenItIsPlenty() {
        #expect(LibrarySpace(availableBytes: 1, estimatedMinutes: 40).room == "≈ 40 min")
        #expect(LibrarySpace(availableBytes: 1, estimatedMinutes: 119).room == "≈ 119 min")
        #expect(LibrarySpace(availableBytes: 1, estimatedMinutes: 1_860).room == "≈ 31 h")
        #expect(LibrarySpace(availableBytes: 1, estimatedMinutes: nil).room == nil)
    }
}

@Suite("Resumen de la sesión guardada")
struct SessionSummaryTests {
    private func manifest(sound: Bool = true, screens count: Int = 1) -> SessionManifest {
        let screens = (1...count).map {
            ScreenTarget(label: "Demo \($0)", width: 1920, height: 1080,
                         geometry: ScreenGeometry(displayUUID: nil, x: 0, y: 0, width: 1920, height: 1080, pointPixelScale: 1), index: $0)
        }
        var manifest = SessionManifest(preset: RecordingPreset(), screens: screens, source: "test")
        manifest.screenAudio = ScreenAudioAttachment(state: sound ? .embedded : .notRequested)
        manifest.duration = MediaTime(value: 252, timescale: 1)
        return manifest
    }
    private let folder = URL(fileURLWithPath: "/demo")

    @Test func eachFileSaysWhatItHolds() {
        var session = manifest()
        var outputs = SessionOutputs()
        outputs.voice = "mic.wav"; outputs.events = "events.ndjson"; outputs.eventCount = 9
        session.outputs = outputs
        let summary = SessionSummary(session, at: folder, markers: 1)
        #expect(summary.files.map(\.title) == ["Pantalla y sonido", "Voz", "Teclas y clics", "1 marcador"])
        #expect(summary.files.map(\.name) == ["screen.mov", "mic.wav", "events.ndjson", "scene.ndjson"])
        #expect(summary.clock == "4:12")
        #expect(summary.contents == "Pantalla y sonido, voz, teclas y clics, 1 marcador")
    }

    @Test func nothingIsPromisedThatIsNotThere() {
        var session = manifest(sound: false, screens: 2)
        var outputs = SessionOutputs()
        outputs.events = "events.ndjson"; outputs.eventCount = 0
        session.outputs = outputs
        #expect(SessionSummary(session, at: folder).files.map(\.title) == ["Pantalla", "Pantalla 2"])
    }

    @Test func anHourHasHours() {
        #expect(SessionSummary(folder: folder, created: .now, seconds: 3_725, files: []).clock == "1:02:05")
        #expect(SessionSummary(folder: folder, created: .now, seconds: .nan, files: []).clock == "0:00")
    }
}
