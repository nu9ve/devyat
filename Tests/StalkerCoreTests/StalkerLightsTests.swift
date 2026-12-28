import Foundation
import Nu9veLights
import Nu9veLightsTesting
import Nu9veMIDI
import Nu9veScene
import Testing
@testable import StalkerCore

private func fixture(_ id: String, _ name: String, on: Bool, brightness: Double? = nil, mirek: Int? = nil, xy: [Double]? = nil,
                     preview: String?, reachable: Bool = true, capabilities: [String] = ["on", "brightness", "color", "temperature"]) -> [String: Any] {
    var state: [String: Any] = ["on": on]
    if let brightness { state["brightness"] = brightness }
    if let mirek { state["mirek"] = mirek }
    if let xy { state["xy"] = xy }
    return ["id": id, "brand": "hue", "name": name, "capabilities": capabilities, "room": "hue:room:sala",
            "bridge": "hue:bridge:001788fffe123456", "reachable": reachable, "state": state, "preview": preview ?? NSNull()]
}

private func inventoryJSON() -> [String: Any] { [
    "contract": "nu9ve-lights/1", "revision": 7,
    "bridges": [["id": "hue:bridge:001788fffe123456", "brand": "hue", "model": "BSB002", "name": "Puente", "state": "paired"]],
    "fixtures": [fixture("hue:techo", "Techo", on: true, brightness: 80, mirek: 366, preview: "#ffc58f"),
                 fixture("hue:lampara", "Lámpara", on: false, brightness: 20, preview: nil),
                 ["id": "kasa:8006A1", "brand": "kasa", "name": "Letrero", "capabilities": ["switch"], "reachable": false,
                  "state": [:], "preview": NSNull(), "needs_klap": true]],
    "groups": [["id": "hue:room:sala", "name": "Sala", "members": ["hue:techo", "hue:lampara"]]],
    "scenes": [], "holds": [:], "protocols": [["name": "hue", "state": "ok"]]
] }

private func viewJSON() -> [String: Any] { [
    "favorites": ["recording"], "own": ["entrevista"], "chosen": [], "suite": ["relax"], "missing": ["gone"],
    "looks": [["id": "recording", "title": "Grabación", "layer": "suite", "color": "#ff2020"],
              ["id": "entrevista", "title": "Entrevista", "layer": "app", "color": "#2040ff"],
              ["id": "relax", "title": "Relax", "layer": "suite"]],
    "transitions": [["id": "cut", "title": "Corte", "ms": 0], ["id": "fast", "title": "Rápida", "ms": 300], ["id": "slow", "title": "Lenta", "ms": 3000]]
] }

private func decode<T: Decodable>(_ json: [String: Any], as: T.Type) throws -> T {
    try JSONDecoder().decode(T.self, from: JSONSerialization.data(withJSONObject: json))
}

private func event(_ json: [String: Any]) throws -> LightsEvent { try decode(json, as: LightsEvent.self) }

private func snapshot(lastLook: String? = nil) throws -> LightsSnapshot {
    LightsSnapshot(inventory: try decode(inventoryJSON(), as: LightsInventory.self), view: try decode(viewJSON(), as: LightsView.self),
                   lastLook: lastLook)
}

nonisolated(unsafe) private let result: [String: Any] = ["transition_ms": 300, "queued": ["hue:room:sala"], "unreachable": [], "skipped": [],
                                     "look": NSNull(), "scene": NSNull()]

@Suite struct StalkerLights {
    @Test func argumentsNameTheLookTheTransitionAndTheStep() {
        #expect(LightsArgument.look("relax")! == ("relax", nil))
        #expect(LightsArgument.look("relax/slow")!.transition == .slow)
        #expect(LightsArgument.look("relax/1200")!.transition == .milliseconds(1200))
        #expect(LightsArgument.look("") == nil)
        #expect(LightsArgument.step("hue:room:sala@up")! == ("hue:room:sala", true))
        #expect(LightsArgument.step(LightsArgument.step("suite:group:desk", up: false))! == ("suite:group:desk", false))
        #expect(LightsArgument.step("hue:room:sala") == nil && LightsArgument.step("@up") == nil)
        // Fixed steps of 25 %: up to the next step, down to the previous; never off by steps.
        #expect(LightsArgument.nextBrightness(from: 40, up: true) == 50)
        #expect(LightsArgument.nextBrightness(from: 50, up: true) == 75)
        #expect(LightsArgument.nextBrightness(from: 100, up: true) == 100)
        #expect(LightsArgument.nextBrightness(from: 40, up: false) == 25)
        #expect(LightsArgument.nextBrightness(from: 25, up: false) == 1)
        #expect(LightsArgument.nextBrightness(from: nil, up: true) == 25)
    }

    @Test func colorsForAPad() {
        #expect(LightColor.nearest("#ff2020") == .red)
        #expect(LightColor.nearest("#2040ff") == .blue)
        // The core's `MIDIColor.nearest`, the same in every app: by hue, white only under a quarter of chroma.
        #expect(LightColor.nearest("#ffc58f") == .orange, "a warm white has chroma enough to be orange")
        #expect(LightColor.nearest("#fff4e8") == .white)
        #expect(LightColor.nearest("#20ff40") == .green)
        #expect(LightColor.nearest("#000000") == nil)
        #expect(LightColor.nearest(LightColor.fromMirek(500)) == .orange, "candle light")
        #expect(LightColor.nearest(LightColor.fromXY(0.675, 0.322)) == .orange, "Hue's red sits at ≈17°, nearer orange (30°)")
        #expect(LightColor.nearest(LightColor.fromXY(0.167, 0.04)) == .purple, "Hue's deep blue leans to violet")
        #expect(LightColor.preview(of: LightState(on: false, mirek: 300), keeping: "#ffffff") == nil)
        #expect(LightColor.preview(of: LightState(on: true, brightness: 10), keeping: "#ff0000") == "#ff0000")
    }

    @Test func eventsUpdateTheSnapshot() throws {
        var s = try snapshot(lastLook: "relax")
        // The agent's expectation after a send: the LED changes at once and the look still holds.
        s.apply([try event(["seq": 8, "type": "state", "fixture": "hue:lampara", "state": ["on": true, "xy": [0.675, 0.322]], "expected": true])])
        #expect(s.isOn("hue:lampara") && s.inventory.revision == 8)
        #expect(s.preview("hue:lampara").flatMap(LightColor.nearest) == .orange, "Hue's red; the pad gets it exact in rgb")
        #expect(s.lastLook == "relax")
        // `state` is only what the device said; what is on its way goes apart, in `expected` (§8).
        let lampara = { s.inventory.fixture("hue:lampara")! }
        #expect(lampara().state.on == false && lampara().expected == LightState(on: true, xy: [0.675, 0.322]))
        // The read confirms it: nothing of it is pending any more, and the look still holds.
        s.apply([try event(["seq": 8, "type": "state", "fixture": "hue:lampara", "state": ["on": true, "xy": [0.675, 0.322]]])])
        #expect(lampara().state.on == true && lampara().expected == nil && s.isOn("hue:lampara"))
        #expect(s.lastLook == nil, "a read is not the agent's expectation")
        s.lastLook = "relax"
        // The person changes a light by hand: no look holds.
        s.apply([try event(["seq": 9, "type": "state", "fixture": "hue:techo", "state": ["on": false]])])
        #expect(s.lastLook == nil && s.preview("hue:techo") == nil)
        s.apply([try event(["seq": 10, "type": "look", "look": "entrevista", "app": "nuun"])])
        #expect(s.lastLook == "entrevista")
        s.apply([try event(["seq": 11, "type": "bridge", "bridge": "hue:bridge:001788fffe123456", "bridge_state": "unreachable"])])
        #expect(s.inventory.bridges[0].state == "unreachable")
        s.apply([try event(["seq": 12, "type": "released", "hold": "rec"])])
        #expect(s.lastLook == nil)
    }

    @Test func readsWinOverWhatWasExpected() throws {
        var s = try snapshot()
        let lampara = { s.inventory.fixture("hue:lampara")! }
        s.apply([try event(["seq": 8, "type": "state", "fixture": "hue:lampara", "state": ["on": true, "brightness": 60], "expected": true])])
        #expect(s.isOn("hue:lampara") && s.brightness("hue:lampara") == 60, "the pad shows it at once")
        // The device did not turn on: the read says so, and the app shows it as it is.
        s.apply([try event(["seq": 9, "type": "state", "fixture": "hue:lampara", "state": ["on": false]])])
        #expect(!s.isOn("hue:lampara") && lampara().expected == LightState(brightness: 60))
        // A command that could not be sent forgets what it expected, for every fixture of its target.
        s.apply([try event(["seq": 10, "type": "state", "fixture": "hue:techo", "state": ["mirek": 200], "expected": true])])
        s.apply([try event(["seq": 11, "type": "failed", "target": "hue:room:sala", "code": "rejected"])])
        #expect(lampara().expected == nil && s.inventory.fixture("hue:techo")?.expected == nil)
        #expect(s.preview("hue:techo") == "#ffc58f", "the read color, not the one that never came")
    }

    @Test func skippedTargetsAreToldAsTheyAre() throws {
        let s = try snapshot()
        let skipped = try decode(["skipped": [["target": "kasa:8006A1", "reason": "unsupported", "code": "needs_klap",
                                              "message": "Este Kasa usa KLAP: sólo lectura"],
                                             ["target": "hue:gone", "reason": "not_found"]]], as: [String: [LightsSkip]].self)["skipped"]!
        #expect(LightsRunner.skippedProblem(skipped, names: s)
                == "Sin cambio en Letrero (Este Kasa usa KLAP: sólo lectura), hue:gone (no existe)")
        #expect(s.readOnly(s.inventory.fixture("kasa:8006A1")!) == "Kasa con KLAP: sólo lectura")
        #expect(s.readOnly(s.inventory.fixture("hue:techo")!) == nil)
        var inventory = try decode(inventoryJSON(), as: LightsInventory.self)
        inventory.fixtures[2].writable = false
        inventory.fixtures[2].readOnly = try decode(["code": "unsupported", "message": "Modelo sin escritura"],
                                                   as: LightsProtocolState.Problem.self)
        #expect(LightsSnapshot(inventory: inventory).readOnly(inventory.fixtures[2]) == "Modelo sin escritura")
    }

    @Test func actionsFollowTheLights() throws {
        var context = ActionContext(recording: .idle, canRecord: true, presets: [], selectedPreset: UUID())
        #expect(context.state("lights.look.select", argument: "relax") == .off, "without the agent, off")
        #expect(StalkerAction.catalog(lights: false).allSatisfy { !$0.isLights })
        context.lights = try snapshot(lastLook: "recording")
        #expect(context.arguments(.selectLook) == ["recording", "entrevista", "relax"])
        #expect(context.arguments(.toggleLights) == ["hue:room:sala", "hue:techo", "hue:lampara", "kasa:8006A1"])
        #expect(context.arguments(.lightsBrightness).prefix(2) == ["hue:room:sala@up", "hue:room:sala@down"])
        #expect(context.state("lights.look.select", argument: "recording") == .active)
        #expect(context.state("lights.look.select", argument: "relax/slow") == .available)
        #expect(context.state("lights.look.select", argument: "gone") == .off)
        #expect(context.state("lights.toggle", argument: "hue:room:sala") == .active, "the room has a lit light")
        #expect(context.state("lights.toggle", argument: "hue:lampara") == .available)
        #expect(context.state("lights.toggle", argument: "kasa:8006A1") == .off, "KLAP: read-only")
        #expect(context.state("lights.brightness", argument: "hue:techo@up") == .available)
        // The pad's LED: the look's color, or what the light shows now.
        let look = MIDIMapping(.control("pad-2-1"), action: "lights.look.select", argument: "entrevista")
        #expect(context.light(look) == MIDILight(.blue, dim: true, rgb: MIDILight.RGB(0x20, 0x40, 0xff)), "exact color in rgb, the closest in color")
        let lit = MIDIMapping(.control("pad-2-2"), action: "lights.look.select", argument: "recording")
        #expect(context.light(lit) == MIDILight(.red, rgb: MIDILight.RGB(hex: "#ff2020")))
        #expect(context.light(MIDIMapping(.control("pad-2-3"), action: "lights.toggle", argument: "hue:techo"))
                == MIDILight(.orange, rgb: MIDILight.RGB(hex: "#ffc58f")), "a warm white: the core's closest (orange), and its exact color")
        #expect(context.light(MIDIMapping(.control("pad-2-4"), action: "lights.toggle", argument: "kasa:8006A1")) == .off, "off has no rgb")
        #expect(context.requestedLight("lights.look.select", argument: "recording") == MIDILight(.red, rgb: MIDILight.RGB(hex: "#ff2020")),
                "the agent gets the exact color too (surface §4)")
        #expect(context.requestedLight("lights.look.select", argument: "relax") == nil, "a look without color: the action's")
        #expect(context.requestedLight("recording.toggle")?.rgb == nil)
        #expect(context.lights?.argumentTitle(.selectLook, "relax/slow") == "Relax · Lenta")
        #expect(context.lights?.argumentTitle(.lightsBrightness, "hue:room:sala@down") == "Sala −")
    }

    /// Direct mode: the Launchpad Pro draws the look's exact color with its RGB SysEx (`feedback.rgb`, max 63).
    @Test func theLaunchpadGetsTheExactColor() throws {
        let profile = try #require(MIDIProfile.bundled().first { $0.id == "novation-launchpad-pro" })
        let pad = try #require(profile.controls.first { $0.id == "pad-2-1" })
        let context = ActionContext(recording: .idle, canRecord: true, presets: [], selectedPreset: UUID(), lights: try snapshot(lastLook: "entrevista"))
        let light = context.light(MIDIMapping(.control(pad.id), action: "lights.look.select", argument: "entrevista"))
        var board = MIDILightBoard(profile: profile)
        let sent = board.update([pad.id: light])
        let sysex = try #require(sent.first { $0.first == 0xf0 })
        #expect(Array(sysex.prefix(7)) == [0xf0, 0x00, 0x20, 0x29, 0x02, 0x10, 0x0b])
        // #2040ff on a scale of 63: 8, 16, 63.
        #expect(Array(sysex.suffix(4)) == [0x08, 0x10, 0x3f, 0xf7])
    }

    @Test func commandsForEachAction() throws {
        let s = try snapshot()
        #expect(s.command("lights.look.select", argument: "relax/slow") == .look("relax", transition: .slow))
        #expect(s.command("lights.look.select", argument: "gone") == nil)
        #expect(s.command("lights.toggle", argument: "hue:room:sala") == .set(target: "hue:room:sala", LightState(on: false)))
        #expect(s.command("lights.toggle", argument: "hue:lampara") == .set(target: "hue:lampara", LightState(on: true)))
        #expect(s.command("lights.brightness", argument: "hue:techo@up") == .set(target: "hue:techo", LightState(on: true, brightness: 100)))
        #expect(s.command("lights.brightness", argument: "hue:techo@down") == .set(target: "hue:techo", LightState(on: true, brightness: 75)))
        #expect(s.command("lights.toggle", argument: "hue:nada") == nil)
        #expect(LightsCommand.look("relax", transition: .milliseconds(1200)).logFields == ["look": "relax", "ms": 1200])
        #expect(LightsCommand.set(target: "hue:techo", LightState(on: true, brightness: 75)).logFields
                == ["target": "hue:techo", "on": true, "brightness": 75])
    }

    @Test func onAirFollowsTheRecording() throws {
        #expect(OnAirLights.step(recording: true, look: "en-el-aire", holding: false) == .put("en-el-aire"))
        #expect(OnAirLights.step(recording: true, look: "en-el-aire", holding: true) == .none, "once")
        #expect(OnAirLights.step(recording: true, look: nil, holding: false) == .none, "no look chosen")
        #expect(OnAirLights.step(recording: false, look: "en-el-aire", holding: true) == .release)
        #expect(OnAirLights.step(recording: false, look: nil, holding: true) == .release, "a hold left behind")
        #expect(OnAirLights.step(recording: false, look: "en-el-aire", holding: false) == .none)
        // The snapshot knows when the hold is on, from the agent's events.
        var s = try snapshot()
        s.apply([try event(["seq": 8, "type": "look", "look": "en-el-aire", "app": "stalker", "hold": OnAirLights.hold])])
        #expect(s.inventory.holds[OnAirLights.hold] != nil)
        s.apply([try event(["seq": 9, "type": "released", "hold": OnAirLights.hold])])
        #expect(s.inventory.holds[OnAirLights.hold] == nil)
    }

    /// Recording puts the look with Stalker's hold; stopping releases it with «Lenta» (§6).
    @Test func onAirHoldsThroughTheAgent() async throws {
        let agent = try FakeLightsAgent { method, params in
            switch method {
            case "lights_look_set": ["data": result]
            case "lights_look_release" where params["hold"] as? String == OnAirLights.hold:
                ["data": ["hold": OnAirLights.hold, "transition_ms": 3000, "restored": ["kasa:letrero"], "kept": [], "queued": []]]
            default: ["error": ["code": "not_found", "message": ""]]
            }
        }
        defer { agent.stop() }
        let client = LightsClient(engines: agent.engines)
        let put = try await OnAirLights.run(.put("en-el-aire"), with: client)
        #expect(put?.queued == ["hue:room:sala"])
        let look = try #require(agent.params(of: "lights_look_set").first)
        #expect(look["look"] as? String == "en-el-aire" && look["app"] as? String == "stalker")
        #expect(look["hold"] as? String == OnAirLights.hold && look["transition"] == nil, "the look's own transition")
        try await OnAirLights.run(.release, with: client)
        let release = try #require(agent.params(of: "lights_look_release").first)
        #expect(release["hold"] as? String == OnAirLights.hold && release["transition"] as? String == "slow")
        // Nothing to release any more is not a problem.
        let gone = try FakeLightsAgent { _, _ in ["error": ["code": "not_found", "message": "no está activa"]] }
        defer { gone.stop() }
        try await OnAirLights.run(.release, with: LightsClient(engines: gone.engines))
    }

    /// The commands reach the agent as nu9ve-lights-v1 §8 says, with `app: stalker`, and fast enough for a pad.
    @Test func runnerSendsThroughTheAgent() async throws {
        let agent = try FakeLightsAgent { method, _ in
            ["lights_look_set", "lights_set"].contains(method) ? ["data": result] : ["error": ["code": "not_found", "message": ""]]
        }
        defer { agent.stop() }
        let client = LightsClient(engines: agent.engines)
        #expect(client.isAvailable)
        try await LightsRunner.run(.set(target: "hue:techo", LightState(on: true)), with: client)   // warm: threads, socket
        let started = ContinuousClock.now
        let r = try await LightsRunner.run(.look("relax", transition: .slow), with: client)
        #expect(ContinuousClock.now - started < .milliseconds(200), "a pad changes the room in under 200 ms")
        #expect(r.queued == ["hue:room:sala"])
        try await LightsRunner.run(.set(target: "hue:room:sala", LightState(on: false)), with: client)
        let look = try #require(agent.params(of: "lights_look_set").first)
        #expect(look["app"] as? String == "stalker" && look["look"] as? String == "relax" && look["transition"] as? String == "slow")
        #expect(look["profile_id"] == nil, "Stalker runs without a person's profile")
        let set = try #require(agent.params(of: "lights_set").last)
        #expect(set["target"] as? String == "hue:room:sala" && (set["state"] as? [String: Any])?["on"] as? Bool == false)
        #expect(set["app"] as? String == "stalker" && set["transition"] as? String == "fast")
        // An agent before 0.4.0 serves no lights: Stalker shows none.
        let old = try FakeLightsAgent(capabilities: ["devices_v1", "surface_v1"]) { _, _ in ["data": [:]] }
        defer { old.stop() }
        #expect(!LightsClient(engines: old.engines).isAvailable)
    }

    @Test func theCatalogWithLightsPassesTheCoreReference() throws {
        let document = StalkerAction.commandsDocument(presets: [(UUID(), "Clean")], scenes: [("pantalla", "Pantalla")], lights: try snapshot())
        let reference = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("vendor/nu9ve-core/scripts/commands-examples.py")
        guard FileManager.default.isExecutableFile(atPath: "/usr/bin/python3") else { return }
        let faces = try validatedFaces(document, reference: reference)
        let surface = try #require(faces["surface_catalog"] as? [[String: Any]])
        let looks = try #require(surface.first { $0["id"] as? String == "lights.look.select" }?["arguments"] as? [[String: String]])
        #expect(looks.map { $0["title"] } == ["Grabación", "Entrevista", "Relax"])
        let without = try validatedFaces(StalkerAction.commandsDocument(presets: [(UUID(), "Clean")]), reference: reference)
        #expect((without["surface_catalog"] as? [[String: Any]])?.contains { ($0["id"] as? String)?.hasPrefix("lights.") == true } == false)
    }

    @Test func aSceneCanPutALook() throws {
        var document = SceneStore.defaults
        document.scenes[2].lights = SceneLights(look: "entrevista", transition: "slow")
        let text = String(decoding: try document.encoded(), as: UTF8.self)
        #expect(text.contains(#""lights" : {"#))
        let again = try SceneDocument.decode(Data(text.utf8))
        #expect(again == document)
        #expect(again.scene("camara")?.lights?.argument == "entrevista/slow")
        #expect(again.scene("pantalla")?.lights == nil)
        #expect(!String(decoding: try SceneStore.defaults.encoded(), as: UTF8.self).contains("lights"), "the defaults stay as they were")
        let bad = text.replacingOccurrences(of: "\"entrevista\"", with: "\"Entrevista!\"")
        #expect(throws: SceneDocument.Problem.badLights("camara")) { try SceneDocument.decode(Data(bad.utf8)) }
    }

    @Test func newLooksAndFavorites() throws {
        let s = try snapshot()
        #expect(LightsLibraryEdit.id(for: "Entrevista cálida", taken: []) == "entrevista-calida")
        #expect(LightsLibraryEdit.id(for: "Relax", taken: ["relax"]) == "relax-2")
        #expect(LightsLibraryEdit.id(for: "¡¡!!", taken: []) == "look")
        let look = try #require(LightsLibraryEdit.look(id: "ahora", title: "Ahora", from: s.inventory))
        let states = try #require(look["states"] as? [[String: Any]])
        #expect(states.count == 2, "only what is within reach")
        #expect(states[0]["target"] as? String == "hue:techo")
        #expect(NSDictionary(dictionary: states[0]["state"] as! [String: Any]) == ["on": true, "brightness": 80, "mirek": 366] as NSDictionary)
        #expect(NSDictionary(dictionary: states[1]["state"] as! [String: Any]) == ["on": false] as NSDictionary, "off is only off")
        #expect(look["color"] as? String == "#ffc58f")
        var document = LightsLibraryEdit.empty(.app("stalker"))
        LightsLibraryEdit.adding(look, to: &document)
        LightsLibraryEdit.toggleFavorite("ahora", in: &document)
        #expect((document["selection"] as? [String: Any])?["favorites"] as? [String] == ["ahora"])
        LightsLibraryEdit.removing("ahora", from: &document)
        #expect((document["looks"] as? [Any])?.isEmpty == true)
        #expect((document["selection"] as? [String: Any])?["favorites"] as? [String] == [])
        #expect(document["app"] as? String == "stalker" && document["layer"] as? String == "app")
    }

    /// Against the core's agent 0.4.0 in QA, only when `NU9VE_LIGHTS_LIVE_ENGINES` names its registry folder
    /// (it serves `NU9VE_QA_LIGHTS`, the fake world of rust/nu9ve-mcp/tests/lights.rs): Stalker's library
    /// goes through the agent, a look and a toggle reach the fake bridge, and the events follow.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["NU9VE_LIGHTS_LIVE_ENGINES"] != nil))
    func againstTheRealAgent() async throws {
        let folder = try #require(ProcessInfo.processInfo.environment["NU9VE_LIGHTS_LIVE_ENGINES"])
        let client = LightsClient(engines: URL(fileURLWithPath: folder, isDirectory: true))
        #expect(client.isAvailable)
        let before = try await client.inventory()
        // A look of Stalker's layer, written by the agent.
        var document = LightsLibraryEdit.empty(.app(LightsRunner.app))
        LightsLibraryEdit.adding(["id": "vivo", "title": "En vivo", "color": "#2040ff",
                                  "states": [["target": "hue:room:sala", "state": ["on": true, "brightness": 40]]]], to: &document)
        LightsLibraryEdit.toggleFavorite("vivo", in: &document)
        try await client.writeLibrary(.app(LightsRunner.app), document: JSONSerialization.data(withJSONObject: document))
        let view = try await client.looks(app: LightsRunner.app)
        #expect(view.favorites == ["vivo"])
        var snapshot = LightsSnapshot(inventory: before, view: view)
        let started = ContinuousClock.now
        let command = try #require(snapshot.command("lights.look.select", argument: "vivo/cut"))
        let r = try await LightsRunner.run(command, with: client)
        #expect(ContinuousClock.now - started < .milliseconds(200))
        #expect(!r.queued.isEmpty)
        let batch = try await client.events(after: before.revision, wait: .milliseconds(500))
        snapshot.apply(batch.events)
        #expect(snapshot.lastLook == "vivo")
        #expect(snapshot.brightness("hue:room:sala") == 40)
        let context = ActionContext(recording: .idle, canRecord: true, presets: [], selectedPreset: UUID(), lights: snapshot)
        #expect(context.state("lights.look.select", argument: "vivo") == .active)
        #expect(context.light(MIDIMapping(.control("pad-2-1"), action: "lights.look.select", argument: "vivo"))
                == MIDILight(.blue, rgb: MIDILight.RGB(hex: "#2040ff")))
        let off = try #require(snapshot.command("lights.toggle", argument: "hue:room:sala"))
        #expect(off == .set(target: "hue:room:sala", LightState(on: false)))
        try await LightsRunner.run(off, with: client)
        let after = try await client.inventory()
        #expect(after.fixtures.allSatisfy { $0.state.on == false })
    }
}
