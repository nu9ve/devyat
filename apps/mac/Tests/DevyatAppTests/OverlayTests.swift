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
    let voice = RecordingVoiceState()
    #expect(!voice.listening)
    voice.take(-38)
    #expect(voice.listening && voice.bars.count == RecordingVoiceState.count)
    #expect(voice.bars.first == 0)
    // A quiet microphone is still plain to see.
    let quiet = voice.bars.last ?? 0
    #expect(quiet > 0.5 && quiet < 0.7)
    voice.take(-120)
    #expect(voice.bars.last == 0 && voice.bars.dropLast().last == quiet)
    voice.take(nil)
    #expect(!voice.listening && voice.bars.allSatisfy { $0 == 0 })
}
