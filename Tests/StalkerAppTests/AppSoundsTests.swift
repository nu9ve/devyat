import Foundation
import Nu9veSound
import Nu9veSoundUI
import Nu9veTheme
import Testing
@testable import Stalker
import StalkerCore

/// The core's `AppSounds` with Stalker's moments and its Appearance record: no audio, no preferences written.
@MainActor @Suite struct AppSoundsTests {
    final class Sink: SoundSink {
        var played: [SoundGesture] = []
        func prepare(theme: SoundTheme, actions: [SoundGesture]) {}
        func play(_ action: SoundGesture, theme: SoundTheme, expression: SoundPlayer.Expression, now: Date) { played.append(action) }
    }

    final class Store {
        var record: AppearanceRecord
        init(_ record: AppearanceRecord = StalkerAppearanceRecord.defaults) { self.record = record }
    }

    let sink = Sink()
    /// Stalker in the background, as a menu bar app usually is.
    let background = SoundContext(active: false, systemEffects: true, recording: false, playback: false, screenReader: false)

    func sounds(_ store: Store, context: SoundContext) -> AppSounds {
        let sounds = AppSounds(source: .appearance(load: { store.record }, save: { store.record = $0 }, followsDefaults: false),
                               defaults: MemoryDefaults(), playback: .init())
        sounds.attach(output: sink, context: context)
        return sounds
    }

    @Test func aMomentSoundsInTheBackgroundAndSaysWhetherItDid() {
        let sounds = sounds(Store(), context: background)
        defer { sounds.detach() }
        #expect(sounds.play(.recordingStarts), "the capture waits for this one")
        #expect(sounds.play(.noteOpens(durationMs: 400)))
        #expect(!sounds.play(.settingsPage(direction: 1)), "only with its window in front")
        sounds.mute()
        #expect(!sounds.play(.recordingStarts), "muted, nothing to wait for")
        #expect(sink.played == [.toggleOn, .popupOpen])
    }

    @Test func whileStalkerRecordsThePolicyDecidesAndTheSavedSessionStillSounds() {
        let sounds = sounds(Store(), context: background)
        defer { sounds.detach() }
        sounds.recording = true
        #expect(sounds.play(.marker), "by default they keep sounding")
        sounds.change { $0.whileRecording = .quietAll }
        #expect(!sounds.play(.marker) && !sounds.play(.notePops(durationMs: 450)))
        #expect(sounds.play(.recordingSaved(failed: false)))
        #expect(sink.played == [.select, .success])
    }

    @Test func anotherSkinShiftsOnce() {
        let store = Store()
        let sounds = sounds(store, context: .calm)
        defer { sounds.detach() }
        store.record.skin = ThemeSkin.terminal.rawValue
        sounds.changed()
        sounds.changed()
        #expect(sink.played == [.shift])
    }

    /// The record of build 42 is read as it was, and a change keeps the rest of it.
    @Test func theSavedSettingsStay() {
        let saved = Data(#"{"skin":"win9x","sound":{"enabled":false,"volume":0.3,"mix":{"alerts":0.5},"while_recording":"quiet_all"}}"#.utf8)
        let store = Store(StalkerAppearanceRecord.read(saved))
        let sounds = sounds(store, context: .calm)
        defer { sounds.detach() }
        #expect(sounds.muted && sounds.settings.volume == 0.3 && sounds.settings.level(of: .alerts) == 0.5)
        #expect(sounds.settings.whileRecording == .quietAll)
        sounds.toggleMuted()
        let read = StalkerAppearanceRecord.read(store.record.data)
        #expect(read.sound.enabled && read.sound.volume == 0.3 && read.sound.whileRecording == .quietAll)
        #expect(read.themeSkin == .win9x)
        #expect(sounds.play(.windowOpened))
    }
}
