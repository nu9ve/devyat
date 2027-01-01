import DevyatCore
import Foundation
import Nu9veStage
import Nu9veTheme
import SwiftUI

/// devyat installs itself: opened from its disk image it shows the case instead of the menu bar item. The copy, the
/// window and the music are the core's (`Nu9veStage`); here go the words, the drawing and what has to end first.
/// The Spanish texts are the ones of the Windows Setup (apps/windows/Devyat.Setup/DevyatSetup.cs), with the English ones
/// beside them. Only the demo offers both until the app itself ships in English.
@MainActor
enum DevyatInstaller {
    static let variable = "DEVYAT_INSTALLER"
    static let modern = "original", poster = "devyat"

    /// What this launch installs, or nil to open the app. It touches nothing of the person's.
    static func offered() -> SelfInstall? { DevyatPaths.current.isQA ? nil : SelfInstall.offered(app: "devyat", variable: variable) }

    /// The art and the music that scripts/build-app.sh takes from the Windows Setup, one folder per style.
    static var assets: URL? { Bundle.main.url(forResource: "Installer", withExtension: nil) }

    static func run(_ install: SelfInstall, assets: URL) {
        StageInstaller.run(install, spec(assets, demo: install.demo, first: ThemeStore.icon, before: wait, keep: keep),
                           silent: ProcessInfo.processInfo.environment["\(variable)_SILENT"] != nil)
    }

    /// The icon that goes with each style. The suite's «original» icon is devyat's; the steel case is the Bender's.
    static func icon(_ style: String) -> AppIconStyle { style == poster ? .original : .bender }

    /// The app's own icon of that style; outside the bundle, the small one of the Windows Setup.
    private static func picture(_ style: String, in folder: URL) -> URL {
        Bundle.main.url(forResource: icon(style) == .original ? "AppIconOriginal" : "AppIcon", withExtension: "icns") ?? folder.appendingPathComponent("icono.png")
    }

    static func spec(_ assets: URL, demo: Bool = false, first: AppIconStyle = .default, language say: StageLanguage = .of(.main), before: (@MainActor () -> StageWait?)? = nil,
                     keep: (@MainActor (StageStyle) -> Void)? = nil) -> StageSpec {
        func style(_ id: String, _ label: String, bpm: Double, _ look: StageLook) -> StageStyle {
            let folder = assets.appendingPathComponent(id, isDirectory: true), printed = id == poster
            return StageStyle(id: id, label: label, look: look, track: StageTrack(folder: folder, bpm: bpm), open: say("Abrir devyat", "Open devyat"), picture: picture(id, in: folder)) {
                CaseScene.painter(folder, printed: printed)
            }
        }
        var result = StageSpec(
            language: say,
            styles: [
                style(modern, say("Moderno", "Modern"), bpm: 108, StageLook(ink: 0xF1EFEA, paper: 0x202224, accent: 0xFF6A62, line: 0x6B7074, selected: 0x43201F,
                                                              go: (0xFF7A72, 0xE23030, 0x1C0303), radius: 3, titleFont: "DINAlternate-Bold", titleSize: 29)),
                style(poster, say("Cartel", "Poster"), bpm: 100, StageLook(ink: 0x1C1710, paper: 0xE6D9B8, accent: 0xA81C14, line: 0x85784F, selected: 0xD3C290,
                                                           go: (0xB4241A, 0xA01A12, 0xFFFFFF), radius: 0, titleFont: "DINAlternate-Bold", titleSize: 31))
            ],
            first: first == .original ? poster : modern,
            size: CaseScene.size, page: CaseScene.page,
            what: say("Graba pantalla, cámara y voz para editar después.", "Record screen, camera and voice to edit later."),
            facts: [StageFact(say("Tus datos", "Your data"), say("Tus sesiones quedan en Películas, en la carpeta devyat", "Your sessions stay in Movies, in the devyat folder"))],
            details: [
                StageFact(say("Si ya lo tienes", "If you have it"),
                          say("La versión nueva reemplaza a la anterior. Si está abierto, le pido que se cierre; mientras graba, espero.",
                              "The new version replaces the old one. If it is open, I ask it to quit; while it records, I wait.")),
                StageFact(say("Tus datos", "Your data"), say("Tus sesiones, tus notas y tus ajustes no se tocan.", "Your sessions, your notes and your settings are not touched.")),
                StageFact(say("Permisos", "Permissions"), say("macOS te pregunta la primera vez que grabes. Instalar no pide ninguno.", "macOS asks you the first time you record. Installing asks for none.")),
                StageFact("Internet", say("Instalar no lo usa.", "Installing does not use it."))
            ],
            doing: say("La caja se abre al terminar.", "The case opens at the end."),
            before: before, keep: keep)
        result.departure = { scene, style, seconds, duration in
            AnyView(CaseExit(scene: scene, printed: style.id == poster, seconds: seconds, duration: duration))
        }
        if demo {
            result.languagePicker = (CGPoint(x: 380, y: 262), { language in
                spec(assets, first: first, language: language, before: before, keep: keep)
            })
        }
        return result
    }

    /// A recording is never cut: the suite's signal says when one is being made, by any devyat, also one still called
    /// Stalker. A voice note is saved by the app itself when it is asked to quit.
    private static let recording = RecordingSignalWatcher(
        folder: RecordingSignal.directory(environment: ProcessInfo.processInfo.environment, home: DevyatPaths.current.home))
    static func wait() -> StageWait? {
        recording.reload()
        return wait(for: recording.derived.sessions)
    }
    static func wait(for sessions: [RecordingSignal.Session], _ say: StageLanguage = .of(.main)) -> StageWait? {
        guard sessions.contains(where: { ["devyat", "stalker"].contains($0.app) && $0.state != .idle }) else { return nil }
        return StageWait(title: say("devyat está grabando", "devyat is recording"),
                         text: say("No toco una grabación. Detenla cuando quieras: en cuanto termine de guardarse, sigo aquí mismo.",
                                   "I don’t touch a recording. Stop it whenever you like: once it is saved, I go on from here."))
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
