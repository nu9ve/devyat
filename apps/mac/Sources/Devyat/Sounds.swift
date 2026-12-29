import Nu9vePeriod
import Nu9veSound
import Nu9veSoundUI
import DevyatCore
import SwiftUI

/// nu9ve-sound-v1 in devyat: the core's `AppSounds` decides and plays; what each of devyat's moments sounds like is in
/// `DevyatSoundMoment`. The settings live in the Appearance record (`sound`, §7).
///
/// The sounds play in this process, which devyat leaves out of what it records, so they never land in the computer
/// audio of `screen.mov`.
@MainActor enum DevyatSounds {
    static let shared = AppSounds(source: .appearance(load: { ThemeStore.record }, save: { ThemeStore.save($0) }),
                                  defaults: ThemeStore.defaults)

    /// Starts sounding. Never in QA: tests, QA captures and previews never open audio.
    static func attach() {
        guard DevyatPaths.current.qaRoot == nil else { return }
        shared.attach()
    }
}

extension AppSounds {
    /// One of devyat's moments, if the settings and the moment allow it. Returns whether it sounds.
    @discardableResult
    func play(_ moment: DevyatSoundMoment, placement: Double = 0) -> Bool {
        play(moment.cue, placement: placement, adjusting: { $0 = moment.context($0) })?.gain != nil
    }
}

/// Configuración › Apariencia, after the skin (§7). «Mientras se graba» is in Grabación, with the rest of what happens
/// while recording. No notifications channel (devyat's carry no theme sound) and no haptics: it has none.
struct SoundSettingsSection: View {
    var sounds = DevyatSounds.shared
    @Environment(\.devyatPalette) private var palette

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Sonidos").font(.headline)
            Text("Suenan con la voz del skin: la burbuja de nota al entrar y al reventar, Grabar antes de empezar y la sesión guardada después de terminar (nunca dentro del video), y las páginas de Configuración. «Mientras se graba» está en Grabación.")
                .font(.caption).foregroundStyle(palette.muted).fixedSize(horizontal: false, vertical: true)
            SoundSettingsRows(sounds: sounds, appName: "devyat", channels: [.interface, .alerts],
                              rows: [.whilePlaying])
        }
    }
}

/// Configuración › Grabación: what devyat's sounds do while this machine records (§6), as a form row.
struct WhileRecordingSoundPicker: View {
    var body: some View {
        SoundRecordingPicker(sounds: DevyatSounds.shared) {
            HStack(spacing: 6) {
                Text("Sonidos mientras se graba")
                Nu9veInfoButton(verbatim: "Vale cuando devyat u otra app de la suite graba, desde la cuenta atrás. Por omisión siguen sonando: la burbuja de nota y los marcadores se oyen en el cuarto, pero nunca entran al audio de la computadora de screen.mov, porque devyat no se graba a sí misma; el micrófono sí puede recogerlos si usas bocinas. «Callar la interfaz» deja sonar sólo los resultados y los avisos. Grabar y la sesión guardada suenan antes y después de la grabación, nunca dentro. Los sonidos se encienden y ajustan en Apariencia.")
            }
        }
    }
}
