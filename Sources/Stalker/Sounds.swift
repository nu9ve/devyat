import Nu9vePeriod
import Nu9veSound
import Nu9veSoundUI
import StalkerCore
import SwiftUI

/// nu9ve-sound-v1 in Stalker: the core's `AppSounds` decides and plays; what each of Stalker's moments sounds like is in
/// `StalkerSoundMoment`. The settings live in the Appearance record (`sound`, §7).
///
/// The sounds play in this process, which Stalker leaves out of what it records, so they never land in the computer
/// audio of `screen.mov`.
@MainActor enum StalkerSounds {
    static let shared = AppSounds(source: .appearance(load: { ThemeStore.record }, save: { ThemeStore.save($0) }),
                                  defaults: ThemeStore.defaults)

    /// Starts sounding. Never in QA: tests, QA captures and previews never open audio.
    static func attach() {
        guard StalkerPaths.current.qaRoot == nil else { return }
        shared.attach()
    }
}

extension AppSounds {
    /// One of Stalker's moments, if the settings and the moment allow it. Returns whether it sounds.
    @discardableResult
    func play(_ moment: StalkerSoundMoment, placement: Double = 0) -> Bool {
        play(moment.cue, placement: placement, adjusting: { $0 = moment.context($0) })?.gain != nil
    }
}

/// Configuración › Apariencia, after the skin (§7). «Mientras se graba» is in Grabación, with the rest of what happens
/// while recording. No notifications channel (Stalker's carry no theme sound) and no haptics: it has none.
struct SoundSettingsSection: View {
    @Environment(\.stalkerPalette) private var palette

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Sonidos").font(.headline)
            Text("Suenan con la voz del skin: la burbuja de nota al entrar y al reventar, Grabar antes de empezar y la sesión guardada después de terminar (nunca dentro del video), y las páginas de Configuración. «Mientras se graba» está en Grabación.")
                .font(.caption).foregroundStyle(palette.muted).fixedSize(horizontal: false, vertical: true)
            SoundSettingsRows(sounds: StalkerSounds.shared, appName: "Stalker", channels: [.interface, .alerts],
                              rows: [.whilePlaying])
        }
    }
}

/// Configuración › Grabación: what Stalker's sounds do while this machine records (§6), as a form row.
struct WhileRecordingSoundPicker: View {
    var body: some View {
        SoundRecordingPicker(sounds: StalkerSounds.shared) {
            HStack(spacing: 6) {
                Text("Sonidos mientras se graba")
                Nu9veInfoButton(verbatim: "Vale cuando Stalker u otra app de la suite graba, desde la cuenta atrás. Por omisión siguen sonando: la burbuja de nota y los marcadores se oyen en el cuarto, pero nunca entran al audio de la computadora de screen.mov, porque Stalker no se graba a sí misma; el micrófono sí puede recogerlos si usas bocinas. «Callar la interfaz» deja sonar sólo los resultados y los avisos. Grabar y la sesión guardada suenan antes y después de la grabación, nunca dentro. Los sonidos se encienden y ajustan en Apariencia.")
            }
        }
    }
}
