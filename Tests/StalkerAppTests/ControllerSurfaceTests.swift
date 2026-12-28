import Foundation
import Nu9veMIDI
import Nu9veSurface
import Nu9veSurfaceTesting
import StalkerCore
import Testing
@testable import Stalker

@MainActor
private func eventually(_ seconds: Double = 5, _ check: () -> Bool) async -> Bool {
    let deadline = Date().addingTimeInterval(seconds)
    while Date() < deadline {
        if check() { return true }
        try? await Task.sleep(for: .milliseconds(20))
    }
    return check()
}

/// Stalker over the surface client (C3d): what it does in each mode, its catalog and states, and the
/// actions it runs. No real controller is touched (practices §7): the core's `FakeAgent`, no profiles, a
/// port name nothing has, and the controller with `opensMIDI: false`, so direct mode never opens CoreMIDI.
@MainActor
@Suite(.serialized, .timeLimit(.minutes(1))) struct ControllerSurface {
    let root = URL(fileURLWithPath: "/tmp/stalker-c3d-\(UUID().uuidString.prefix(8))", isDirectory: true)
    let clean = UUID(), multicam = UUID()

    private func model(devices: Bool) throws -> (ControllerModel, URL) {
        let store = ControllerStore(url: root.appendingPathComponent("controllers/_/stalker.json"))
        var device = MIDIDeviceMap(match: "Nu9ve test port", profile: nil)
        device.assign(.address(MIDIAddress(MIDIKey(kind: .cc, channel: 0, number: 10))), action: "recording.toggle")
        try store.save(MIDIMapFile(enabled: true, devices: devices ? [device] : []))
        let agent = root.appendingPathComponent("agent")
        return (ControllerModel(store: store, agentFolder: agent, profiles: [], opensMIDI: false), agent)
    }

    @Test func withTheAgentStalkerSaysHelloSendsItsStatesAndRunsItsActions() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        let (controller, folder) = try model(devices: true)
        let agent = try FakeAgent(folder: folder)
        defer { agent.stop() }
        var recording = ActionContext.Recording.idle
        var ran: [(String, String?, String?)] = []
        var values: [Double?] = []
        controller.context = { [clean, multicam] in
            ActionContext(recording: recording, canRecord: true, presets: [clean, multicam], selectedPreset: clean)
        }
        controller.presetName = { [clean] in $0 == clean ? "Clean" : "Multicam" }
        controller.perform = { action, argument, control, value in ran.append((action, argument, control)); values.append(value) }
        controller.start()

        #expect(controller.surfaceMode == .agent)
        #expect(await eventually { agent.types().first == "hello" })
        let hello = agent.received[0]
        #expect(hello["app"] as? String == "stalker")
        #expect(hello["contract"] as? String == "nu9ve-surface/1")
        let catalog = hello["catalog"] as? [[String: Any]] ?? []
        #expect(catalog.map { $0["id"] as? String } == StalkerAction.catalog(lights: false).map(\.id), "no agent lights in this test")
        let select = catalog.first { $0["id"] as? String == "preset.select" }
        #expect((select?["arguments"] as? [[String: Any]])?.map { $0["title"] as? String } == ["Clean", "Multicam"])
        #expect(catalog.first?["color"] as? String == "red")
        // A voice note is momentary (surface §4): the agent sends 1 on press and 0 on release, for hold to talk.
        let note = catalog.first { $0["id"] as? String == "notes.capture" }
        #expect(note?["momentary"] as? Bool == true)
        #expect((note?["arguments"] as? [[String: Any]])?.map { $0["value"] as? String } == ["toggle", "hold"])
        let states = hello["states"] as? [[String: Any]] ?? []
        #expect(states.contains { $0["action"] as? String == "recording.toggle" && $0["state"] as? String == "available" })
        #expect(states.contains { $0["argument"] as? String == clean.uuidString && $0["state"] as? String == "active" })

        agent.send(["type": "welcome", "contract": "nu9ve-surface/1", "agent": "0.3.0",
                    "devices": [["device": "test-1", "profile": NSNull(), "port": "Nu9ve test port"]]])
        #expect(await eventually { controller.portName == "Nu9ve test port" })
        agent.send(["type": "page", "page": true, "device": "test-1"])
        #expect(await eventually { controller.pages == ["test-1"] })

        agent.send(["type": "action", "action": "recording.toggle", "device": "test-1", "control": "left-8", "via": "zone", "host_ns": 1])
        #expect(await eventually { ran.count == 1 })
        #expect(ran.first?.0 == "recording.toggle" && ran.first?.2 == "left-8")
        #expect(values.first == .some(nil))
        agent.send(["type": "action", "action": "notes.capture", "argument": "hold", "value": 1, "device": "test-1", "control": "left-5",
                    "via": "zone", "host_ns": 2])
        agent.send(["type": "action", "action": "notes.capture", "argument": "hold", "value": 0, "device": "test-1", "control": "left-5",
                    "via": "zone", "host_ns": 3])
        #expect(await eventually { ran.count == 3 })
        #expect(ran[1].0 == "notes.capture" && ran[1].1 == "hold" && values[1] == 1 && values[2] == 0)
        ran.removeAll(); values.removeAll()
        ran.append(("recording.toggle", nil, "left-8"))

        // Only what changed, with the breathing light Stalker asks for while recording.
        recording = .recording
        controller.refresh()
        #expect(await eventually { agent.types().last == "states" })
        let changed = agent.received.last?["states"] as? [[String: Any]] ?? []
        let toggle = changed.first { $0["action"] as? String == "recording.toggle" }
        #expect(toggle?["state"] as? String == "active")
        #expect((toggle?["light"] as? [String: Any])?["motion"] as? String == "pulse")
        #expect(!changed.contains { $0["action"] as? String == "preset.next" && $0["state"] as? String == "available" })

        controller.focus()
        #expect(await eventually { agent.types().contains("focus") })

        // Practices §7, on quit: every action off and effects out, a moment, then `bye`; and nothing after.
        agent.clear()
        var left = false
        controller.leave { left = true }
        #expect(await eventually { left })
        #expect(await eventually { agent.types().contains("bye") })
        let types = agent.types()
        #expect(types.firstIndex(of: "states").map { $0 < types.firstIndex(of: "bye")! } == true, "off before bye")
        let off = agent.received.filter { $0["type"] as? String == "states" }.flatMap { $0["states"] as? [[String: Any]] ?? [] }
        #expect(off.contains { $0["action"] as? String == "recording.toggle" && $0["state"] as? String == "off" })
        #expect(!off.contains { $0["state"] as? String != "off" }, "only off on the way out")
        let before = agent.received.count
        recording = .idle
        controller.refresh()
        controller.focus()
        try? await Task.sleep(for: .milliseconds(150))
        #expect(agent.received.count == before, "nothing is sent after leaving")
    }

    @Test func aFallenAgentLeavesStalkerDirectAfterTwoSeconds() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        let (controller, folder) = try model(devices: true)
        let agent = try FakeAgent(folder: folder)
        controller.context = { [clean] in ActionContext(recording: .idle, canRecord: true, presets: [clean], selectedPreset: clean) }
        controller.start()
        #expect(controller.surfaceMode == .agent)
        #expect(await eventually { agent.types().first == "hello" })
        agent.stop()
        #expect(await eventually(1) { controller.surfaceMode == .waiting })
        #expect(await eventually(4) { controller.surfaceMode == .direct }, "surface §7: two seconds, then direct")
        var left = false
        controller.leave { left = true }
        #expect(await eventually { left }, "direct and closed (opensMIDI: false): it leaves at once")
    }

    @Test func withoutAMapStalkerStaysDirectAndSaysNothing() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        let (controller, folder) = try model(devices: false)
        let agent = try FakeAgent(folder: folder)
        defer { agent.stop() }
        controller.start()
        #expect(controller.surfaceMode == .direct, "surface §8: an app without a map does not connect")
        try? await Task.sleep(for: .milliseconds(200))
        #expect(agent.types().isEmpty)
        controller.shutdown()
    }

    // MARK: - The suite page (surface §12.3)

    private func suite(sendsTo app: String?) throws {
        let mappings: [[String: Any]] = app.map { app in [
            ["control": "pad-8-8", "action": "suite.app.action", "argument": ["app": app, "action": "recording.toggle"]],
            ["control": "pad-8-7", "action": "suite.app.action", "argument": ["app": app, "action": "notes.capture", "argument": "toggle"]]
        ] } ?? [["control": "left-1", "action": "suite.app.open", "argument": ["app": "nuun"]]]
        let file: [String: Any] = ["schemaVersion": 1, "suitePage": ["enabled": true, "devices": [
            ["match": "Launchpad Pro", "profile": "novation-launchpad-pro", "mappings": mappings]]]]
        let folder = root.appendingPathComponent("controllers")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        // As nüün writes it: a sibling and a rename, which the folder's events see.
        let temporary = folder.appendingPathComponent(".suite.json.tmp")
        try JSONSerialization.data(withJSONObject: file).write(to: temporary)
        _ = try FileManager.default.replaceItemAt(folder.appendingPathComponent("suite.json"), withItemAt: temporary)
    }

    private func offModel() throws -> (ControllerModel, URL) {
        let store = ControllerStore(url: root.appendingPathComponent("controllers/_/stalker.json"))
        var device = MIDIDeviceMap(match: "Nu9ve test port", profile: nil)
        device.assign(.address(MIDIAddress(MIDIKey(kind: .cc, channel: 0, number: 10))), action: "recording.toggle")
        try store.save(MIDIMapFile(enabled: false, devices: [device]))
        return (ControllerModel(store: store, agentFolder: root.appendingPathComponent("agent"), profiles: [], opensMIDI: false),
                root.appendingPathComponent("agent"))
    }

    @Test func withControlesOffTheSuitePageStillReachesStalker() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        try suite(sendsTo: "stalker")
        let (controller, folder) = try offModel()
        let agent = try FakeAgent(folder: folder)
        defer { agent.stop() }
        var ran: [(String, String?, String?, Double?)] = []
        controller.context = { [clean] in ActionContext(recording: .idle, canRecord: true, presets: [clean], selectedPreset: clean) }
        controller.perform = { action, argument, control, value in ran.append((action, argument, control, value)) }
        controller.start()

        #expect(!controller.enabled && controller.suiteLinked)
        #expect(await eventually { agent.types().first == "hello" }, "§12.3: hello with the map off, only for the suite page")
        let catalog = agent.received[0]["catalog"] as? [[String: Any]] ?? []
        #expect(catalog.contains { $0["id"] as? String == "recording.toggle" })
        #expect(catalog.contains { $0["id"] as? String == "notes.capture" })
        // The agent kept both presses while Stalker started; they come right after the welcome.
        agent.send(["type": "welcome", "contract": "nu9ve-surface/1", "agent": "0.8.0",
                    "devices": [["device": "lp-1", "profile": "novation-launchpad-pro", "port": "Launchpad Pro MK3 LPProMK3 MIDI"]]])
        agent.send(["type": "action", "action": "recording.toggle", "via": "suite", "device": "lp-1", "control": "pad-8-8", "host_ns": 1])
        agent.send(["type": "action", "action": "notes.capture", "argument": "toggle", "via": "suite", "device": "lp-1",
                    "control": "pad-8-7", "host_ns": 2])
        #expect(await eventually { ran.count == 2 })
        #expect(ran.first?.0 == "recording.toggle" && ran.first?.3 == nil)
        #expect(ran.last?.0 == "notes.capture" && ran.last?.1 == "toggle" && ran.last?.3 == nil, "a press without value: a toggle")
        #expect(controller.surfaceMode == .agent && controller.pages.isEmpty)

        // The agent goes away: Stalker waits for it and never opens the controller itself.
        agent.stop()
        #expect(await eventually(4) { controller.surfaceMode == .direct })
        #expect(controller.portName == nil)
        controller.shutdown()
    }

    /// Surface §12.3: opened hidden by the suite page, Stalker says so in `hello` and takes no page; coming to the
    /// front ends it.
    @Test func openedHiddenItSaysSoInHello() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        try suite(sendsTo: "stalker")
        let (controller, folder) = try offModel()
        let agent = try FakeAgent(folder: folder)
        defer { agent.stop() }
        controller.context = { [clean] in ActionContext(recording: .idle, canRecord: true, presets: [clean], selectedPreset: clean) }
        controller.startedHidden()
        controller.start()
        #expect(await eventually { agent.types() == ["hello"] })
        #expect(agent.received.first?["hidden"] as? Bool == true)
        controller.focus()
        #expect(await eventually { agent.types().contains("focus") })
        controller.shutdown()
    }

    @Test func theSuitePageLinkFollowsSuiteJSONAndTheSwitch() async throws {
        defer { try? FileManager.default.removeItem(at: root) }
        try suite(sendsTo: nil)
        let (controller, folder) = try offModel()
        let agent = try FakeAgent(folder: folder)
        defer { agent.stop() }
        controller.context = { [clean] in ActionContext(recording: .idle, canRecord: true, presets: [clean], selectedPreset: clean) }
        controller.start()
        try? await Task.sleep(for: .milliseconds(200))
        #expect(agent.types().isEmpty && controller.surfaceMode == nil, "surface §8: no map on and no suite action, no connection")

        try suite(sendsTo: "stalker")
        #expect(await eventually { agent.types() == ["hello"] }, "suite.json changed: read again by events")
        #expect(controller.suiteLinked)

        // «Controles» on: hello again, now with the map, and the agent gives it pages as usual.
        agent.clear()
        controller.setEnabled(true)
        #expect(await eventually { agent.types().contains("hello") })
        #expect(controller.surfaceMode == .agent)

        // Off again: leaves as always, then back to a connection for the suite page.
        agent.clear()
        controller.setEnabled(false)
        #expect(await eventually { agent.types().contains("bye") && agent.types().last == "hello" })

        // The suite page no longer sends anything to Stalker: it disconnects.
        agent.clear()
        try suite(sendsTo: "nuun")
        #expect(await eventually { agent.types() == ["bye"] })
        #expect(await eventually { controller.surfaceMode == nil && !controller.suiteLinked })
        controller.shutdown()
    }
}
