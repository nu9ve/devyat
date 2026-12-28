import Combine
import CoreGraphics
import Foundation
import Testing
@testable import Devyat

/// The recording clock sits at the top center of the visible frame, under the menu bar, on that screen.
@Test func recordingClockSitsAtTheTopCenterOfItsScreen() {
    let visible = CGRect(x: 1440, y: 0, width: 1920, height: 1055)
    let origin = OverlayLayout.clockOrigin(size: CGSize(width: 260, height: 56), visible: visible)
    #expect(origin == CGPoint(x: 1440 + 960 - 130, y: 1055 - 56 - 8))
}

/// The note's bubble is centered, a little above the middle.
@Test func noteBubbleIsCenteredSlightlyHigh() {
    let screen = CGRect(x: 0, y: 0, width: 1000, height: 800)
    let origin = OverlayLayout.bubbleOrigin(size: CGSize(width: 500, height: 300), screen: screen)
    #expect(origin.x == 250)
    #expect(abs(origin.y - 298) <= 1)
}

/// Silence draws a resting line, a normal voice most of a bar, a loud one a full bar.
@Test func voiceLevelDrawsAsABar() {
    #expect(OverlayLayout.bar(-120) == 0)
    #expect(OverlayLayout.bar(-55) == 0)
    #expect(OverlayLayout.bar(-12) == 1)
    #expect(OverlayLayout.bar(0) == 1)
    let speech = OverlayLayout.bar(-20)
    #expect(speech > 0.7 && speech < 1)
}

@Test func overlayClockReadsMinutesThenHours() {
    #expect(OverlayLayout.clock(0) == "0:00")
    #expect(OverlayLayout.clock(65.9) == "1:05")
    #expect(OverlayLayout.clock(3600 + 62) == "1:01:02")
    #expect(OverlayLayout.clock(-3) == "0:00")
}

/// The bubble keeps the newest words in view and cuts at a word.
@Test func transcriptTailKeepsTheNewestWords() {
    #expect(OverlayLayout.tail("hola mundo", 50) == "hola mundo")
    let tail = OverlayLayout.tail("uno dos tres cuatro cinco seis", 14)
    #expect(tail.hasPrefix("…"))
    #expect(tail.hasSuffix("cinco seis"))
    #expect(!tail.contains("tres"))
}

@Test func bubbleHintFollowsTheControl() {
    #expect(OverlayLayout.hint(trigger: "hotkey").contains("⌘⇧8"))
    #expect(OverlayLayout.hint(trigger: "midi").contains("pad"))
    #expect(OverlayLayout.hint(trigger: "suite").contains("pad"))
    #expect(OverlayLayout.hint(trigger: "menu").contains("clic"))
}

/// The recording's waveform moves with the voice, rests in silence, and is not there without a microphone.
@MainActor @Test func recordingWaveformFollowsTheVoice() {
    let voice = VoiceBars(count: 14, top: -26)
    #expect(!voice.listening)
    voice.take(-38)
    #expect(voice.listening && voice.bars.count == voice.count)
    #expect(voice.bars.first == 0)
    // A quiet microphone is still plain to see.
    let quiet = voice.bars.last ?? 0
    #expect(quiet > 0.5 && quiet < 0.7)
    voice.take(-120)
    #expect(voice.bars.last == 0 && voice.bars.dropLast().last == quiet)
    voice.take(nil)
    #expect(!voice.listening && voice.bars.allSatisfy { $0 == 0 })
}

/// A sample moves the waveform's own layers and publishes nothing: the overlay is not laid out again 24 times a second.
@MainActor @Test func aSampleMovesOnlyTheWaveform() {
    let note = NoteBubbleState(), view = WaveformView(count: 6)
    view.frame = CGRect(x: 0, y: 0, width: 60, height: 40)
    view.layoutSubtreeIfNeeded()
    note.voice.add(view)
    note.take(-20, elapsed: 1.01)
    var changes = 0
    let watch = note.objectWillChange.sink { changes += 1 }, voice = note.voice.objectWillChange.sink { changes += 1 }
    for step in 1...20 { note.take(-20, elapsed: 1.01 + Double(step) / 24) }
    #expect(changes == 0)
    #expect((view.layer?.sublayers ?? []).allSatisfy { abs($0.bounds.height - 40 * OverlayLayout.bar(-20)) < 0.01 })
    note.take(-20, elapsed: 2.0)
    #expect(changes == 1 && note.elapsed == 2)
    withExtendedLifetime((watch, voice)) {}
}

/// The bubble and the wave go into the video by default, each with its own switch; the single switch of before still
/// counts for the one that has not been touched.
@Test func theBubbleAndTheWaveGoIntoTheVideoApart() throws {
    let suite = "app.nu9ve.devyat.test.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    #expect(OverlayPreferences.noteInVideo(in: defaults) == NoteInVideo(bubble: true, sweep: true))
    defaults.set(false, forKey: OverlayPreferences.noteSweepInVideoKey)
    #expect(OverlayPreferences.noteInVideo(in: defaults) == NoteInVideo(bubble: true, sweep: false))
    defaults.set(false, forKey: OverlayPreferences.noteInVideoKey)
    defaults.set(true, forKey: OverlayPreferences.noteSweepInVideoKey)
    #expect(OverlayPreferences.noteInVideo(in: defaults) == NoteInVideo(bubble: false, sweep: true))
}
