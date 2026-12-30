import AppKit
import DevyatCapture
import DevyatCore
import NuMacShell
import Nu9veTheme
import SwiftUI

/// The screens of the catalog (`screens.json`, nu9ve-screens-v1), with sample data written here.
@MainActor
enum DevyatScreens {
    nonisolated static var isRunning: Bool { ScreenRun.isRequested }

    /// A file in the run's own folder, gone with it: no preference of the person is read nor written.
    nonisolated(unsafe) static let defaults: UserDefaults =
        DevyatPaths.current.qaRoot.flatMap { UserDefaults(suiteName: $0.appendingPathComponent("screens").path) } ?? UserDefaults()

    static func prepare() {
        guard isRunning else { return }
        guard DevyatPaths.current.isQA else {
            FileHandle.standardError.write(Data("--qa-screens necesita DEVYAT_QA_ROOT: nunca con los datos de la persona.\n".utf8))
            exit(2)
        }
        try? FileManager.default.createDirectory(at: DevyatPaths.current.home, withIntermediateDirectories: true)
        ScreenRun.prepare()
    }

    static func start(model: AppModel) -> Bool {
        ScreenRun.start(stops(model), apply: { look in
            var record = DevyatAppearanceRecord.defaults
            record.skin = look.theme
            record.mode = look.dark ? .dark : .light
            ThemeStore.save(record)
        })
    }

    private static func stops(_ model: AppModel) -> [ScreenRun.Stop] {
        func stage(_ id: String, at place: Alignment = .topTrailing, _ sample: @escaping () -> AppModel.Sample,
                   over content: @escaping () -> some View) -> ScreenRun.Stop {
            ScreenRun.Stop(id, settle: .milliseconds(900), show: {
                let sample = sample()
                model.show(sample)
                return window(ScreenStage(recording: sample.state == .recording ? model.clockText : nil, place: place, blurred: id == "note", content: content))
            })
        }
        return [
            stage("setup") { var sample = idle; sample.screenPermission = false; return sample } over: { panel(model) },
            stage("choose") { choosing } over: { panel(model) },
            stage("recording") { recording } over: { panel(model) },
            stage("note", at: .center) { recording } over: { ScreenStage<EmptyView>.Note() },
            stage("saved") { saved } over: { panel(model) },
            stage("camera", at: .bottomTrailing) { recording } over: { ScreenStage<EmptyView>.Guide() },
        ]
    }

    static func panel(_ model: AppModel) -> some View {
        RecorderMenu(model: model, openSettings: { _ in }).modifier(PanelSurface()).modifier(DevyatAppearance(themesWindow: false))
            .shadow(color: .black.opacity(0.35), radius: 18, y: 8)
    }

    // MARK: - Sample data

    static var preset: RecordingPreset {
        var preset = RecordingPreset()
        preset.name = "Curso"
        preset.microphoneEnabled = true
        preset.microphoneDeviceID = "mic"
        preset.systemAudioEnabled = true
        return preset
    }

    static let folder = URL(fileURLWithPath: "/Volumes/Demo/devyat/Curso de cerámica")

    static var note: VoiceNote {
        VoiceNote(id: "nota", created: Calendar.current.date(bySettingHour: 10, minute: 21, second: 0, of: .now) ?? .now, text: "Repetir la toma del torno con más luz", language: "es", duration: 6,
                  folder: folder, audio: nil, transcribed: true, session: nil)
    }

    static var idle: AppModel.Sample {
        AppModel.Sample(
            microphones: [AudioDeviceChoice(id: "mic", name: "Micrófono USB", inputChannels: 2, sampleRate: 48_000)],
            sources: [SourceChoice(id: "display:1", label: "Pantalla integrada · 1512 × 982 pt · principal", displayUUID: "1")],
            space: LibrarySpace(availableBytes: 412_000_000_000, estimatedMinutes: 1_860), preset: preset, note: note)
    }

    /// A window of the desk, chosen to be recorded.
    static var choosing: AppModel.Sample {
        var sample = idle
        sample.preset.captureMode = .window
        sample.preset.windowApplicationBundleID = "demo"; sample.preset.windowTitle = ScreenStage<EmptyView>.document
        sample.sources = [SourceChoice(id: "window:1", label: "Presentación — \(ScreenStage<EmptyView>.document)", applicationBundleID: "demo",
                                       windowTitle: ScreenStage<EmptyView>.document)]
        sample.project = "Curso de cerámica"; sample.note = nil
        return sample
    }

    static var recording: AppModel.Sample {
        var sample = idle
        sample.state = .recording; sample.elapsed = 252; sample.voice = 0.24; sample.system = 0.07; sample.markers = 2
        sample.project = "Curso de cerámica"
        return sample
    }

    static var saved: AppModel.Sample {
        var sample = idle
        sample.summary = SessionSummary(folder: folder, project: "Curso de cerámica", created: .now, seconds: 252, files: [
            .init(kind: .screen, title: "Pantalla y sonido", name: "screen.mov"), .init(kind: .voice, title: "Voz", name: "mic.wav"),
            .init(kind: .scene, title: "2 marcadores", name: SceneEventLog.fileName),
        ])
        return sample
    }

    private static func window(_ view: some View) -> NSWindow {
        let window = NSWindow(contentRect: .zero, styleMask: [.borderless], backing: .buffered, defer: false)
        let host = NSHostingController(rootView: view)
        host.sizingOptions = [.preferredContentSize]
        window.contentViewController = host
        window.isReleasedWhenClosed = false
        window.isOpaque = false
        window.backgroundColor = .clear
        window.setContentSize(host.view.fittingSize)
        DispatchQueue.main.async { window.makeFirstResponder(nil) }
        return window
    }
}
