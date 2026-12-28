import CoreGraphics
import Nu9veTheme
import Testing
@testable import Stalker

/// The glass spring: from 0, past 1 by about 9 % near a quarter of a second, settled by 0.6 s.
@Test func glassSpringOvershootsAndSettles() {
    #expect(GlassMotion.spring(0) == 0)
    let peak = stride(from: 0.0, through: 0.6, by: 0.005).map { GlassMotion.spring($0) }.max() ?? 0
    #expect(peak > 1.07 && peak < 1.12)
    #expect(abs(GlassMotion.spring(0.8) - 1) < 0.01)
}

@Test func sweepCurvesRunFromTheirEnds() {
    #expect(GlassMotion.lean(0) == 0 && GlassMotion.lean(1) == 1)
    #expect(GlassMotion.crest(0) == 0 && GlassMotion.crest(1) == 1)
    #expect(GlassMotion.crest(0.3) > 0.5)   // fast out of the point
    #expect(GlassMotion.fade(0) == 1 && GlassMotion.fade(1) == 0)
}

@Test func sweepReachesTheFarthestCorner() {
    let rect = CGRect(x: 0, y: 0, width: 300, height: 400)
    #expect(GlassMotion.reach(from: CGPoint(x: 0, y: 0), in: rect) == 500)
    #expect(GlassMotion.reach(from: CGPoint(x: 150, y: 200), in: rect) == 250)
}

/// Each era crosses the screen its own way, in the theme's own colours.
@Test func sweepFollowsTheSkin() {
    let pink = ThemeColor(0.95, 0.3, 0.6)
    func style(_ skin: ThemeSkin) -> SweepStyle {
        OverlayTheme.sweep(skin: skin, roles: ThemeRoles(skin: skin, dark: true, base: pink))
    }
    let glass = style(.glass)
    #expect(glass.shape == .ring && glass.core == ThemeRoles(skin: .glass, dark: true, base: pink).accent && glass.blur > 0)
    let terminal = style(.terminal)
    #expect(terminal.shape == .band(dx: 0, dy: -1) && terminal.phosphor != nil)
    let mac = style(.classicMac)
    #expect(mac.hard && mac.dither && mac.oneBit && mac.bend == 0)
    #expect(terminal.pixelate > 0 && style(.win9x).gray)
    let windows = style(.win9x)
    #expect(windows.shape == .band(dx: 1, dy: 0) && windows.dither)
    #expect(style(.gothic).run > glass.run)
}
