import Foundation
import Nu9veSound
import Nu9veTheme
import Testing
@testable import DevyatCore

/// nu9ve-sound-v1 in devyat: what each moment sounds like and when (decision of 2026-12-15).
@Suite struct DevyatSoundsTests {
    /// devyat in the background, as a menu bar app usually is.
    let background = SoundContext(active: false, systemEffects: true, recording: false, playback: false, screenReader: false)
    var recording: SoundContext { var c = background; c.recording = true; return c }

    func settings(_ policy: SoundRecordingPolicy) -> SoundSettings {
        var s = SoundSettings.default
        s.whileRecording = policy
        return s
    }

    @Test func eachMomentReportsItsSignal() {
        #expect(DevyatSoundMoment.recordingStarts.cue.gesture == .toggleOn)
        #expect(DevyatSoundMoment.recordingSaved(failed: false).cue.gesture == .success)
        #expect(DevyatSoundMoment.recordingSaved(failed: true).cue.gesture == .error)
        #expect(DevyatSoundMoment.noteOpens(durationMs: 400).cue.gesture == .popupOpen)
        #expect(DevyatSoundMoment.notePops(durationMs: 450).cue.gesture == .popupClose)
        #expect(DevyatSoundMoment.marker.cue.gesture == .select)
        #expect(DevyatSoundMoment.settingsPage(direction: -1).cue == SoundCue(.tab, direction: -1))
        #expect(DevyatSoundMoment.windowOpened.cue.gesture == .open)
    }

    @Test func theBubbleAndTheEdgesSoundWithDevyatInTheBackground() {
        for moment in [DevyatSoundMoment.recordingStarts, .noteOpens(durationMs: 400), .notePops(durationMs: 450),
                       .recordingSaved(failed: false)] {
            #expect(moment.decision(settings: .default, context: background).gain != nil, "\(moment)")
        }
        // Settings only sounds with its window in front.
        #expect(DevyatSoundMoment.settingsPage(direction: 1).decision(settings: .default, context: background) == .quiet(.background))
    }

    @Test func theSavedSessionSoundsAfterTheCaptureEvenWhileTheSignalStillSaysQuiet() {
        #expect(DevyatSoundMoment.recordingSaved(failed: false).decision(settings: settings(.quietAll), context: recording).gain != nil)
    }

    @Test func markersAndTheBubbleFollowWhileRecording() {
        for moment in [DevyatSoundMoment.marker, .noteOpens(durationMs: 400), .notePops(durationMs: 450)] {
            #expect(moment.decision(settings: settings(.quietAll), context: recording).gain == nil)
            #expect(moment.decision(settings: settings(.quietInterface), context: recording).gain == nil)
            #expect(moment.decision(settings: settings(.keepPlaying), context: recording).gain != nil)
        }
        // Sound 1.1: without a choice in the record they keep sounding while recording.
        #expect(DevyatSoundMoment.marker.decision(settings: .default, context: recording).gain != nil)
        // The start of a recording another app is making stays quiet: it would land in that one.
        #expect(DevyatSoundMoment.recordingStarts.decision(settings: settings(.quietAll), context: recording).gain == nil)
    }

    @Test func mutedNothingSounds() {
        var off = SoundSettings.default
        off.enabled = false
        #expect(DevyatSoundMoment.recordingSaved(failed: false).decision(settings: off, context: background).gain == nil)
        #expect(DevyatSoundMoment.noteOpens(durationMs: nil).decision(settings: off, context: background).gain == nil)
    }

    @Test func everySkinOfDevyatHasAVoice() {
        for skin in ThemeSkin.allCases {
            #expect(SoundTheme.forSkin(skin.rawValue, dark: false) != nil, "\(skin)")
        }
    }
}
