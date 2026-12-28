import Foundation
import Nu9veScene
import Testing
@testable import StalkerCore

@Suite struct SceneStoreTests {
    private func folder() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("stalker-scenes-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    @Test func defaultsAreValidAndWrittenOnlyOnce() throws {
        try SceneStore.defaults.validate()
        #expect(SceneStore.defaults.scenes.map(\.id) == ["pantalla", "pantalla-pip", "camara"])
        let root = try folder()
        defer { try? FileManager.default.removeItem(at: root) }
        let store = SceneStore(url: root.appendingPathComponent("scenes.json"))
        guard case .scenes(let missing) = store.load() else { Issue.record("a missing file is the defaults"); return }
        #expect(missing == SceneStore.defaults)
        #expect(try store.writeDefaultsIfMissing())
        #expect(try !store.writeDefaultsIfMissing())
        guard case .scenes(let written) = store.load() else { Issue.record("written defaults read back"); return }
        #expect(written == SceneStore.defaults)
    }

    @Test func anUnreadableFileIsKeptAndTheDefaultsRun() throws {
        let root = try folder()
        defer { try? FileManager.default.removeItem(at: root) }
        let url = root.appendingPathComponent("scenes.json")
        let future = Data(#"{"schemaVersion": 9, "scenes": []}"#.utf8)
        try future.write(to: url)
        let store = SceneStore(url: url)
        guard case .unusable(let document, _) = store.load() else { Issue.record("a future file is unusable"); return }
        #expect(document == SceneStore.defaults)
        #expect(try !store.writeDefaultsIfMissing())
        #expect(try Data(contentsOf: url) == future)
    }

    @Test func sceneEventsHaveTheDesignShape() throws {
        let scene = SceneEventLog.Event.scene(.scene(id: "pantalla-pip", transition: SceneTransition(kind: .fade, ms: 250)),
                                              t: 30_100_000, source: .midi, control: "pad-1-2")
        let object = try #require(JSONSerialization.jsonObject(with: scene.line) as? [String: Any])
        #expect(object["type"] as? String == "scene" && object["scene"] as? String == "pantalla-pip")
        #expect(object["transition"] as? String == "fade" && object["ms"] as? Int == 250 && object["t"] as? Int == 30_100_000)
        #expect(object["control"] as? String == "pad-1-2" && object["source"] as? String == "midi")
        let pip = SceneEventLog.Event.scene(.pip(visible: true, corner: .bottomRight), t: 1, source: .keyboard, control: nil)
        let line = String(decoding: pip.line, as: UTF8.self)
        #expect(line == #"{"corner":"bottomRight","source":"keyboard","t":1,"type":"pip","visible":true}"# + "\n")
    }
}
