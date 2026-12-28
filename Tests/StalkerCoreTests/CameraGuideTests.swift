import CoreGraphics
import Foundation
import Testing
@testable import StalkerCore

/// Clipper's worked example (multicam_manifest/geometry.rs): 1920 × 1080 in hd_1080p, 3:4 m.
@Test func cameraGuideMatchesClippersLegacyPiP() {
    var guide = CameraGuide(corner: .topRight, aspect: .portrait, size: .m, canvas: .hd1080p)
    #expect(guide.pipRect(canvasWidth: 1920, height: 1080) == CGRect(x: 1499, y: 101, width: 344, height: 460))
    guide.corner = .bottomRight
    #expect(guide.pipRect(canvasWidth: 1920, height: 1080) == CGRect(x: 1499, y: 519, width: 344, height: 460))
    guide.corner = .topLeft
    #expect(guide.pipRect(canvasWidth: 1920, height: 1080).minX == 77)
}

/// Each aspect and size takes Clipper's height table, scaled by the canvas.
@Test func cameraGuideSizesFollowClippersTable() {
    let wide = CameraGuide(aspect: .wide, size: .xl, canvas: .hd43)
    #expect(wide.pipRect(canvasWidth: 1440, height: 1080).size == CGSize(width: 674, height: 380))
    let square = CameraGuide(aspect: .square, size: .s, canvas: .source)
    #expect(square.pipRect(canvasWidth: 2880, height: 1800).size == CGSize(width: 500, height: 500))
}

/// With the screen's own frame the guide is the PiP itself; in another shape the screen is contained.
@Test func cameraGuideSitsOverTheRecordedScreen() {
    let screen = CGSize(width: 1920, height: 1080)
    let own = CameraGuide(canvas: .source).rect(screen: screen)
    #expect(abs(own.minX - 1499.0 / 1920) < 0.0001 && abs(own.minY - 89.0 / 1080) < 0.0001)
    // A 16:10 screen in a 16:9 edit: bands at the sides; the right corner passes the screen's edge.
    let laptop = CameraGuide(canvas: .hd1080p).rect(screen: CGSize(width: 2880, height: 1800))
    #expect(laptop.maxX > 1)
    #expect(abs(laptop.minY - 101.0 / 1080) < 0.0001)
}

@Test func draggedGuideLandsOnTheNearestCorner() {
    #expect(CameraGuide.corner(nearest: CGPoint(x: 0.2, y: 0.1)) == .topLeft)
    #expect(CameraGuide.corner(nearest: CGPoint(x: 0.9, y: 0.2)) == .topRight)
    #expect(CameraGuide.corner(nearest: CGPoint(x: 0.1, y: 0.8)) == .bottomLeft)
    #expect(CameraGuide.corner(nearest: CGPoint(x: 0.7, y: 0.9)) == .bottomRight)
}

/// The line Clipper reads: its own field names and values, and the rect over the screen.
@Test func pipLayoutLineUsesClippersNames() throws {
    let guide = CameraGuide(corner: .bottomLeft, aspect: .square, size: .l)
    let line = guide.event(t: 1_500_000, screen: CGSize(width: 1920, height: 1080), source: .overlay).line
    let object = try #require(try JSONSerialization.jsonObject(with: line) as? [String: Any])
    #expect(object["type"] as? String == "pip_layout")
    #expect(object["t"] as? Int == 1_500_000)
    #expect(object["source"] as? String == "overlay")
    #expect(object["pip_position"] as? String == "bottom_left")
    #expect(object["pip_aspect"] as? String == "1:1")
    #expect(object["pip_size"] as? String == "l")
    #expect(object["canvas"] as? String == "source")
    #expect(object["visible"] as? Bool == true)
    #expect((object["rect"] as? [Double])?.count == 4)
}

// MARK: - 1.7: layouts and one line per gesture

/// A guide kept before 1.7 has no `layout`: it is still a PiP, with what it had.
@Test func guideKeptBeforeLayoutsIsAPiP() throws {
    let old = #"{"corner":"bottom_left","aspect":"16:9","size":"xl","canvas":"hd_1080p","radius":16}"#
    let guide = try JSONDecoder().decode(CameraGuide.self, from: Data(old.utf8))
    #expect(guide == CameraGuide(layout: .pip, corner: .bottomLeft, aspect: .wide, size: .xl, canvas: .hd1080p))
    let unknown = #"{"layout":"grid","corner":"top_left"}"#
    #expect(try JSONDecoder().decode(CameraGuide.self, from: Data(unknown.utf8)).layout == .pip)
}

/// Clipper's `split_focus_pose` on 1920 × 1080: a third, 640 wide, and the screen in the rest with a 32 px margin.
@Test func splitFocusFollowsClippersPose() throws {
    let screen = CGSize(width: 1920, height: 1080)
    var guide = CameraGuide(layout: .splitFocus, corner: .topLeft, canvas: .hd1080p)
    var c = guide.composition(screen: screen)
    #expect(c.camera == CGRect(x: 0, y: 0, width: 640, height: 1080))
    let left = try #require(c.screen)
    #expect(abs(left.minX - 672) < 0.5 && abs(left.width - 1216) < 0.5)
    guide.corner = .bottomRight
    c = guide.composition(screen: screen)
    #expect(c.camera == CGRect(x: 1280, y: 0, width: 640, height: 1080))
    guide.layout = .splitEqual
    #expect(guide.composition(screen: screen).camera?.width == 960)
}

/// `cine_rail` and `diptych` put the camera on the side of `pip_position`, mirrored as Clipper does.
@Test func sideLayoutsMirrorWithTheCorner() throws {
    let screen = CGSize(width: 1920, height: 1080)
    var rail = CameraGuide(layout: .cineRail, corner: .topLeft, canvas: .hd1080p)
    let left = try #require(rail.composition(screen: screen).camera)
    #expect(abs(left.minX - 67.2) < 0.01 && abs(left.width - 403.2) < 0.01)
    rail.corner = .topRight
    let right = try #require(rail.composition(screen: screen).camera)
    #expect(abs(right.maxX - (1920 - 67.2)) < 0.01)
    let diptych = CameraGuide(layout: .diptych, corner: .bottomLeft, canvas: .hd1080p).composition(screen: screen)
    let (shown, camera) = (try #require(diptych.screen), try #require(diptych.camera))
    #expect(shown.minX > camera.maxX)
}

/// Only the screen, or only the camera: Clipper's `fullscreen`, with the primary.
@Test func fullscreenLayoutsShowOneOfThem() {
    let screen = CGSize(width: 2880, height: 1800)
    let only = CameraGuide(layout: .screen).composition(screen: screen)
    #expect(only.camera == nil && only.screen != nil)
    let camera = CameraGuide(layout: .camera).composition(screen: screen)
    #expect(camera.screen == nil && camera.camera == CGRect(x: 0, y: 0, width: 2880, height: 1800))
    #expect(CameraGuide(layout: .camera).cameraOverScreen(screen: screen) == nil)
}

/// On a portrait frame Clipper draws only the PiP and full screen.
@Test func portraitFramesOfferOnlyWhatClipperDraws() {
    #expect(CameraGuide.Layout.available(canvasWidth: 1080, height: 1920) == [.pip, .screen, .camera])
    #expect(CameraGuide.Layout.available(canvasWidth: 1920, height: 1080).count == CameraGuide.Layout.allCases.count)
}

/// The 1.7 line: `layout` with Clipper's name, `primary` and `visible` for full screen, `rect` only with both.
@Test func pipLayoutLineCarriesTheLayout() throws {
    let screen = CGSize(width: 1920, height: 1080)
    func object(_ guide: CameraGuide) throws -> [String: Any] {
        try #require(try JSONSerialization.jsonObject(with: guide.event(t: 10, screen: screen, source: .overlay).line) as? [String: Any])
    }
    let pip = try object(CameraGuide())
    #expect(pip["layout"] as? String == "pip" && pip["primary"] == nil && pip["visible"] as? Bool == true)
    let split = try object(CameraGuide(layout: .splitFocus, corner: .topRight))
    #expect(split["layout"] as? String == "split_focus" && split["pip_position"] as? String == "top_right")
    #expect((split["rect"] as? [Double])?.count == 4)
    let screenOnly = try object(CameraGuide(layout: .screen))
    #expect(screenOnly["layout"] as? String == "fullscreen" && screenOnly["primary"] as? String == "screen")
    #expect(screenOnly["visible"] as? Bool == false && screenOnly["rect"] == nil)
    let cameraOnly = try object(CameraGuide(layout: .camera))
    #expect(cameraOnly["layout"] as? String == "fullscreen" && cameraOnly["primary"] as? String == "camera")
    #expect(cameraOnly["visible"] as? Bool == true)
    #expect(CameraGuide().event(t: -5, screen: screen, source: .overlay).t == 0)
}

/// One line per gesture: the first waits until the guide holds still and keeps the start's time; changes closer
/// than 300 ms are one line, the last, with the time it landed; going back to what was written writes nothing.
@Test func settlerWritesOneLinePerGesture() throws {
    var settler = CameraGuideSettler()
    let start = CameraGuide()
    settler.propose(CameraGuide(corner: .topLeft), at: 0)
    #expect(settler.pending == nil) // Not recording: nothing.
    settler.begin(start, at: 10)
    #expect(settler.settle(now: 10.1) == nil)
    // A change in the first moments replaces the first line and keeps its time and source.
    settler.propose(CameraGuide(corner: .topLeft), at: 10.2)
    #expect(settler.settle(now: 10.4) == nil)
    let settledFirst = settler.settle(now: 10.5)
    let first = try #require(settledFirst)
    #expect(first.at == 10 && first.source == .recording && first.guide.corner == .topLeft)
    // A burst of clicks on the grid and the menus: one line, the last state, at the time of the last.
    settler.propose(CameraGuide(corner: .topRight), at: 20)
    settler.propose(CameraGuide(corner: .bottomRight), at: 20.15)
    settler.propose(CameraGuide(corner: .bottomRight, size: .xl), at: 20.25)
    #expect(settler.due == 20.55)
    #expect(settler.settle(now: 20.5) == nil)
    let settledBurst = settler.settle(now: 20.55)
    let burst = try #require(settledBurst)
    #expect(burst.source == .overlay && burst.at == 20.25 && burst.guide == CameraGuide(corner: .bottomRight, size: .xl))
    // There and back before it settles: nothing.
    settler.propose(CameraGuide(corner: .topLeft), at: 30)
    settler.propose(CameraGuide(corner: .bottomRight, size: .xl), at: 30.1)
    #expect(settler.pending == nil && settler.settle(now: 31) == nil)
    // Stopping drops what has not settled.
    settler.propose(CameraGuide(layout: .screen), at: 40)
    settler.end()
    #expect(settler.settle(now: 41) == nil)
}
