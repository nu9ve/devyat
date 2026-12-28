import DevyatCore
import Foundation
import Nu9veStage
import Nu9veTheme

/// devyat installs itself: opened from its disk image it shows the case instead of the menu bar item. The copy, the
/// window and the music are the core's (`Nu9veStage`); here go the words, the drawing and what has to end first.
/// The same texts as the Windows Setup (apps/windows/Devyat.Setup/DevyatSetup.cs).
@MainActor
enum DevyatInstaller {
    static let variable = "DEVYAT_INSTALLER"
    static let modern = "original", poster = "devyat"

    /// What this launch installs, or nil to open the app. It touches nothing of the person's.
    static func offered() -> SelfInstall? { DevyatPaths.current.isQA ? nil : SelfInstall.offered(app: "devyat", variable: variable) }

    /// The art and the music that scripts/build-app.sh takes from the Windows Setup, one folder per style.
    static var assets: URL? { Bundle.main.url(forResource: "Installer", withExtension: nil) }

    static func run(_ install: SelfInstall, assets: URL) {
        StageInstaller.run(install, spec(assets, first: ThemeStore.icon, before: wait, keep: keep),
                           silent: ProcessInfo.processInfo.environment["\(variable)_SILENT"] != nil)
    }

    /// The icon that goes with each style. The suite's «original» icon is devyat's; the steel case is the Bender's.
    static func icon(_ style: String) -> AppIconStyle { style == poster ? .original : .bender }

    static func spec(_ assets: URL, first: AppIconStyle = .default, before: (@MainActor () -> StageWait?)? = nil,
                     keep: (@MainActor (StageStyle) -> Void)? = nil) -> StageSpec {
        func style(_ id: String, _ label: String, bpm: Double, _ look: StageLook) -> StageStyle {
            let folder = assets.appendingPathComponent(id, isDirectory: true), printed = id == poster
            return StageStyle(id: id, label: label, look: look, track: StageTrack(folder: folder, bpm: bpm), install: "Abrir la caja", open: "Abrir devyat") {
                CaseScene.painter(folder, printed: printed)
            }
        }
        return StageSpec(
            styles: [
                style(modern, "Moderno", bpm: 108, StageLook(ink: 0xF1EFEA, paper: 0x202224, accent: 0xFF6A62, line: 0x6B7074, selected: 0x43201F,
                                                              go: (0xFF7A72, 0xE23030, 0x1C0303), radius: 3, titleFont: "DINAlternate-Bold", titleSize: 29)),
                style(poster, "Cartel", bpm: 100, StageLook(ink: 0x1C1710, paper: 0xE6D9B8, accent: 0xA81C14, line: 0x85784F, selected: 0xD3C290,
                                                           go: (0xB4241A, 0xA01A12, 0xFFFFFF), radius: 0, titleFont: "DINAlternate-Bold", titleSize: 31))
            ],
            first: first == .original ? poster : modern,
            size: CaseScene.size, page: CaseScene.page,
            what: "Graba pantalla, cámara y voz para editar después.",
            facts: [StageFact("Tus datos", "Tus sesiones quedan en Películas, en la carpeta devyat")],
            details: [
                StageFact("Si ya lo tienes", "La versión nueva reemplaza a la anterior. Si está abierto, le pido que se cierre; mientras graba, espero."),
                StageFact("Tus datos", "Tus sesiones, tus notas y tus ajustes no se tocan."),
                StageFact("Permisos", "macOS te pregunta la primera vez que grabes. Instalar no pide ninguno."),
                StageFact("Internet", "Instalar no lo usa.")
            ],
            doing: "La caja se abre al terminar.",
            before: before, keep: keep)
    }

    /// A recording is never cut: the suite's signal says when one is being made, by any devyat, also one still called
    /// Stalker. A voice note is saved by the app itself when it is asked to quit.
    private static let recording = RecordingSignalWatcher(
        folder: RecordingSignal.directory(environment: ProcessInfo.processInfo.environment, home: DevyatPaths.current.home))
    static func wait() -> StageWait? {
        recording.reload()
        return wait(for: recording.derived.sessions)
    }
    static func wait(for sessions: [RecordingSignal.Session]) -> StageWait? {
        guard sessions.contains(where: { ["devyat", "stalker"].contains($0.app) && $0.state != .idle }) else { return nil }
        return StageWait(title: "devyat está grabando", text: "No toco una grabación. Detenla cuando quieras: en cuanto termine de guardarse, sigo aquí mismo.")
    }

    /// Only the icon changes. What Stalker left comes first, as when the app opens: a record written before would hide it.
    private static func keep(_ style: StageStyle) {
        FormerData.adoptAtLaunch()
        var record = ThemeStore.record
        guard record.icon != icon(style.id) else { return }
        record.icon = icon(style.id)
        ThemeStore.save(record)
    }
}

extension FormerData {
    /// Before anything reads its settings: what the app left when it was called Stalker.
    @discardableResult
    static func adoptAtLaunch() -> [String] {
        let isQA = DevyatPaths.current.isQA
        return adopt(defaults: isQA ? nil : .standard, formerDefaults: UserDefaults.standard.persistentDomain(forName: bundleID))
    }
}
