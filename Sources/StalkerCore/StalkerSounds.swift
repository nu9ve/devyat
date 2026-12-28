import Foundation
import Nu9veSound

/// nu9ve-sound-v1 in Stalker: what each of its moments sounds like, and when (decision of the user, 2026-12-15).
///
/// - The edges of a recording sound outside it: `toggleOn` at «Grabar», before the countdown (with no countdown the
///   capture waits for the sound to end), and `success` or `error` once the session is saved and the capture is
///   closed. Neither lands in the video; the end also sounds with Stalker in the background, like a long job.
/// - The voice note's bubble sounds as it comes in (`popupOpen`) and as it bursts (`popupClose`), each as long as its
///   animation, wherever the person is: it is Stalker's own surface in front.
/// - A marker is a light `select`. It only exists while recording, so it follows «Mientras se graba»: with
///   «Callar todo» it never sounds; with «Seguir sonando», the default, it sounds in the room and never in the computer
///   audio of `screen.mov`: Stalker leaves itself out.
/// - Opening Settings or About sounds `open` (`windowOpen`, sound §2), only when the window was not already on screen.
/// - Settings: `tab` between pages. Stalker counts as in front only with a window of its own in front, otherwise it is
///   a menu bar app in the background. Another skin's `shift` is not here: the core's `AppSounds` plays it by itself.
public enum StalkerSoundMoment: Equatable, Sendable {
    case recordingStarts
    case countdownCancelled
    case recordingSaved(failed: Bool)
    case noteOpens(durationMs: Double?)
    case notePops(durationMs: Double?)
    case marker
    case settingsPage(direction: Int)
    case windowOpened

    /// The component signal it reports (§2).
    public var cue: SoundCue {
        switch self {
        case .recordingStarts: SoundCue(.toggleOn)
        case .countdownCancelled: SoundCue(.toggleOff)
        case .recordingSaved(let failed): SoundCue(failed ? .jobFailed : .jobSucceeded)
        case .noteOpens(let ms): SoundCue(.popupOpen, durationMs: ms)
        case .notePops(let ms): SoundCue(.popupClose, durationMs: ms)
        case .marker: SoundCue(.select)
        case .settingsPage(let direction): SoundCue(.tab, direction: direction)
        case .windowOpened: SoundCue(.windowOpen)
        }
    }

    /// The moment as Stalker plays it: the overlays and the edges of a recording are its own surface in front even
    /// with the app in the background; the end of a recording sounds after its capture closed, while the recording
    /// signal may still say `quiet` for a moment.
    public func context(_ context: SoundContext) -> SoundContext {
        var next = context
        switch self {
        case .recordingStarts, .countdownCancelled, .noteOpens, .notePops, .marker, .windowOpened:
            next.active = true
        case .recordingSaved:
            next.active = true
            next.recording = false
        case .settingsPage:
            break
        }
        return next
    }

    /// Whether it plays, and at what gain, with these settings at this moment.
    public func decision(settings: SoundSettings, context: SoundContext) -> SoundDecision {
        SoundDecision.of(cue, settings: settings, context: self.context(context))
    }
}
