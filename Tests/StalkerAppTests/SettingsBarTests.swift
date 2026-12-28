import Foundation
import Testing
@testable import Stalker
import Nu9veScene

/// macos-app-v1 §1: the bar yields by steps, section name first, then the state; the action never goes.
@Test func settingsBarYieldsByStepsAndKeepsTheAction() {
    #expect(SettingsBarLayout(width: 700) == SettingsBarLayout(showsSection: true, showsState: true))
    #expect(SettingsBarLayout(width: 420) == SettingsBarLayout(showsSection: false, showsState: true))
    #expect(SettingsBarLayout(width: 320) == SettingsBarLayout(showsSection: false, showsState: false))
}

@Test func settingsSectionOfEarlierBuildsResolves() {
    #expect(SettingsPage.resolve("library") == "storage", "Biblioteca is now Almacenamiento")
    #expect(SettingsPage.resolve("nuun") == "storage", "nüün lives inside Almacenamiento")
    #expect(SettingsPage.resolve("camera") == "camera")
    #expect(SettingsPage.resolve("gone") == "recording", "an unknown key opens the first page")
    #expect(Set(SettingsPage.all.map(\.key)).count == SettingsPage.all.count, "keys are unique")
}

@Test func pipShapeAndSizeKeepTheirCorner() {
    var layer = SceneLayer(source: .camera(uniqueID: nil), rect: SceneRect(0.72, 0.70, 0.25, 0.25), role: .pip)
    #expect(CameraSettings.shape(of: layer) == .rect)
    CameraSettings.apply(.rounded, to: &layer)
    #expect(CameraSettings.shape(of: layer) == .rounded && layer.radius > 0)
    CameraSettings.apply(.circle, to: &layer)
    #expect(layer.mask == .circle && CameraSettings.shape(of: layer) == .circle)
    CameraSettings.resize(&layer, width: 0.4, aspect: 16.0 / 9)
    #expect(abs(layer.rect.width - 0.4) < 1e-9 && abs(layer.rect.height - 0.4) < 1e-9, "same proportion")
    #expect(SceneLayout.corner(of: layer.rect) == .bottomRight && layer.rect.x >= 0 && layer.rect.x + layer.rect.width <= 1, "same corner, inside the scene")
}

/// nu9ve-surface-v1 §12.2: the suite page opens `stalker://controls` with Stalker, on that page.
@Test func aStalkerURLOpensItsPageOfSettings() {
    #expect(SettingsPage.page(for: URL(string: "stalker://controls")!) == "controls")
    #expect(SettingsPage.page(for: URL(string: "STALKER://Notes")!) == "notes")
    #expect(SettingsPage.page(for: URL(string: "stalker://nowhere")!) == nil)
    #expect(SettingsPage.page(for: URL(string: "stalker:controls")!) == nil)
    #expect(SettingsPage.page(for: URL(string: "https://controls")!) == nil)
}
