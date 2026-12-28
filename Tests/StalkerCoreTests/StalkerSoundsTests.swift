import Foundation
import Nu9veSound
import Nu9veTheme
import Testing
@testable import StalkerCore

/// nu9ve-sound-v1 in Stalker: what each moment sounds like and when (decision of 2026-12-15).
@Suite struct StalkerSoundsTests {
    /// Stalker in the background, as a menu bar app usually is.
    let background = SoundContext(active: false, systemEffects: true, recording: false, playback: false, screenReader: false)
    var recording: SoundContext { var c = background; c.recording = true; return c }

    func settings(_ policy: SoundRecordingPolicy) -> SoundSettings {
        var s = SoundSettings.default
        s.whileRecording = policy
        return s
    }

    @Test func eachMomentReportsItsSignal() {
        #expect(StalkerSoundMoment.recordingStarts.cue.gesture == .toggleOn)
        #expect(StalkerSoundMoment.recordingSaved(failed: false).cue.gesture == .success)
        #expect(StalkerSoundMoment.recordingSaved(failed: true).cue.gesture == .error)
        #expect(StalkerSoundMoment.noteOpens(durationMs: 400).cue.gesture == .popupOpen)
        #expect(StalkerSoundMoment.notePops(durationMs: 450).cue.gesture == .popupClose)
        #expect(StalkerSoundMoment.marker.cue.gesture == .select)
        #expect(StalkerSoundMoment.settingsPage(direction: -1).cue == SoundCue(.tab, direction: -1))
        #expect(StalkerSoundMoment.windowOpened.cue.gesture == .open)
    }

    @Test func theBubbleAndTheEdgesSoundWithStalkerInTheBackground() {
        for moment in [StalkerSoundMoment.recordingStarts, .noteOpens(durationMs: 400), .notePops(durationMs: 450),
                       .recordingSaved(failed: false)] {
            #expect(moment.decision(settings: .default, context: background).gain != nil, "\(moment)")
        }
        // Settings only sounds with its window in front.
        #expect(StalkerSoundMoment.settingsPage(direction: 1).decision(settings: .default, context: background) == .quiet(.background))
    }

    @Test func theSavedSessionSoundsAfterTheCaptureEvenWhileTheSignalStillSaysQuiet() {
        #expect(StalkerSoundMoment.recordingSaved(failed: false).decision(settings: settings(.quietAll), context: recording).gain != nil)
    }

    @Test func markersAndTheBubbleFollowWhileRecording() {
        for moment in [StalkerSoundMoment.marker, .noteOpens(durationMs: 400), .notePops(durationMs: 450)] {
            #expect(moment.decision(settings: settings(.quietAll), context: recording).gain == nil)
            #expect(moment.decision(settings: settings(.quietInterface), context: recording).gain == nil)
            #expect(moment.decision(settings: settings(.keepPlaying), context: recording).gain != nil)
        }
        // Sound 1.1: without a choice in the record they keep sounding while recording.
        #expect(StalkerSoundMoment.marker.decision(settings: .default, context: recording).gain != nil)
        // The start of a recording another app is making stays quiet: it would land in that one.
        #expect(StalkerSoundMoment.recordingStarts.decision(settings: settings(.quietAll), context: recording).gain == nil)
    }

    @Test func mutedNothingSounds() {
        var off = SoundSettings.default
        off.enabled = false
        #expect(StalkerSoundMoment.recordingSaved(failed: false).decision(settings: off, context: background).gain == nil)
        #expect(StalkerSoundMoment.noteOpens(durationMs: nil).decision(settings: off, context: background).gain == nil)
    }

    @Test func everySkinOfStalkerHasAVoice() {
        for skin in ThemeSkin.allCases {
            #expect(SoundTheme.forSkin(skin.rawValue, dark: false) != nil, "\(skin)")
        }
    }
}
