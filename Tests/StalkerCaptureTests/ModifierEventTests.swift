import Foundation
import Testing
import StalkerCore
@testable import StalkerCapture

@Test func controlFunctionHoldInEitherOrderAndRelease() throws {
    for fnFirst in [false, true] {
        var state = ModifierEventState()
        let first = state.update(t: 1, code: fnFirst ? 63 : 59, mods: fnFirst ? ["fn"] : ["ctrl"])
        #expect(first?.phase == "down")
        let bothEvent = state.update(t: 2, code: fnFirst ? 59 : 63, mods: ["ctrl", "fn"])
        let both = try #require(bothEvent)
        #expect(both.mods == ["ctrl", "fn"])
        #expect(both.phase == "down")
        // Release the first key; either release ends the chord immediately.
        let released = state.update(t: 3, code: fnFirst ? 63 : 59, mods: fnFirst ? ["ctrl"] : ["fn"])
        #expect(released?.mods == (fnFirst ? ["ctrl"] : ["fn"]))
        #expect(released?.phase == "up")
        #expect(state.update(t: 4, code: fnFirst ? 59 : 63, mods: [])?.mods == [])
    }
}

@Test func implicitFunctionFlagCannotStartHoldAndDuplicateFlagsAreIgnored() {
    var state = ModifierEventState()
    #expect(state.update(t: 1, code: 59, mods: ["ctrl", "fn"])?.mods == ["ctrl"])
    #expect(state.update(t: 2, code: 59, mods: ["ctrl", "fn"]) == nil)
    #expect(state.update(t: 3, code: 63, mods: ["ctrl", "fn"])?.key == "fn")
    // The Fn state comes from its own transitions, not an unrelated flag snapshot.
    #expect(state.update(t: 4, code: 56, mods: ["ctrl", "shift"])?.mods == ["ctrl", "shift", "fn"])
    state = ModifierEventState() // recorder resets at every privacy/tap gap
    #expect(state.update(t: 5, code: 59, mods: ["ctrl", "fn"])?.mods == ["ctrl"])
}

@Test func modifierSnapshotsRoundTripWithCursorAnchorAndEmptyRelease() throws {
    var state = ModifierEventState()
    _ = state.update(t: 1, code: 59, mods: ["ctrl"])
    let bothEvent = state.update(t: 2, code: 63, mods: ["ctrl", "fn"])
    var both = try #require(bothEvent)
    both.pt = [50, 80]; both.n = [0.5, 0.8]; both.track = "screen"
    let encoder = InputEventLog.encoder()
    let decoded = try JSONDecoder().decode(InputEvent.self, from: encoder.encode(both))
    #expect(decoded == both)
    _ = state.update(t: 3, code: 59, mods: ["fn"])
    let releaseEvent = state.update(t: 4, code: 63, mods: [])
    let release = try #require(releaseEvent)
    #expect(try JSONDecoder().decode(InputEvent.self, from: encoder.encode(release)).mods == [])
}
