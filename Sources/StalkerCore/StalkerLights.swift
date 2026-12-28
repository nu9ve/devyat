import Foundation
import Nu9veLights
import Nu9veMIDI

// L1-Stalker (core docs/lights-next.md §6, contracts/nu9ve-lights-v1.md): what Stalker's lights actions
// read and send. The agent owns the bridges; Stalker only asks it, through `LightsClient`. Without an agent
// that serves `lights_v1` there is no snapshot, the lights actions are off and Settings shows no Lights.

/// What the lights actions read: the agent's inventory, the looks Stalker sees and the last look put.
public struct LightsSnapshot: Equatable, Sendable {
    public var inventory: LightsInventory
    /// `lights_looks` for Stalker; nil until it is read (or when it failed).
    public var view: LightsView?
    /// The last look any app put (`look` event), until a light changes by hand or a hold is released.
    public var lastLook: String?

    public init(inventory: LightsInventory, view: LightsView? = nil, lastLook: String? = nil) {
        self.inventory = inventory; self.view = view; self.lastLook = lastLook
    }

    /// The looks in the order Stalker shows them: favorites, its own, the suite's chosen and the rest.
    public var looks: [LightsLook] { view?.ordered ?? [] }

    /// What a toggle or a brightness step can name: the bridge's rooms and zones, the suite's groups, then
    /// each fixture.
    public var targets: [(id: String, name: String)] {
        inventory.groups.map { ($0.id, $0.name) } + inventory.fixtures.map { ($0.id, $0.name) }
    }

    public func targetName(_ id: String) -> String? { targets.first { $0.id == id }?.name }

    /// The fixtures behind a target: its members, or the fixture itself.
    public func fixtures(of target: String) -> [LightsFixture] {
        if let group = inventory.groups.first(where: { $0.id == target }) {
            return group.members.compactMap(inventory.fixture)
        }
        return inventory.fixture(target).map { [$0] } ?? []
    }

    /// Any fixture of the target is on, counting what is on its way (`LightsFixture.shown`, §8).
    public func isOn(_ target: String) -> Bool { fixtures(of: target).contains { $0.shown.on == true } }
    public func isReachable(_ target: String) -> Bool { fixtures(of: target).contains(where: \.reachable) }

    /// The brightness of the brightest lit fixture of the target; nil when all are off.
    public func brightness(_ target: String) -> Double? {
        fixtures(of: target).map(\.shown).filter { $0.on == true }.compactMap(\.brightness).max()
    }

    /// `#rrggbb` of what the target shows now, with what is on its way: the first lit fixture's.
    public func preview(_ target: String) -> String? {
        fixtures(of: target).lazy.compactMap { fixture in
            fixture.expected == nil ? fixture.preview : LightColor.preview(of: fixture.shown, keeping: fixture.preview)
        }.first
    }

    /// Why the agent cannot write a fixture now (§2), in the person's words; nil when it can.
    public func readOnly(_ fixture: LightsFixture) -> String? {
        guard fixture.writable == false || fixture.needsKlap == true else { return nil }
        if let message = fixture.readOnly?.message, !message.isEmpty { return message }
        return fixture.needsKlap == true ? "Kasa con KLAP: sólo lectura" : "sólo lectura"
    }

    /// Follows the agent's events (§8): states and bridges change here; `inventory` and `library` need a new
    /// read, which `LightsClient.watch()` does by itself.
    public mutating func apply(_ events: [LightsEvent]) {
        for event in events {
            switch event.type {
            case "state":
                guard let id = event.fixture, let index = inventory.fixtures.firstIndex(where: { $0.id == id }) else { continue }
                var fixture = inventory.fixtures[index]
                if let change = event.state {
                    if event.expected == true {
                        // On its way: `state` keeps what the device said until a read confirms it (§8).
                        fixture.expected = (fixture.expected ?? LightState()).merged(change)
                    } else {
                        // A read wins: what it says is shown, and nothing of those fields is pending any more.
                        fixture.state = fixture.state.merged(change)
                        fixture.expected = fixture.expected?.without(change)
                        fixture.preview = LightColor.preview(of: fixture.state, keeping: fixture.preview)
                    }
                }
                if let reachable = event.reachable { fixture.reachable = reachable }
                inventory.fixtures[index] = fixture
                // A change that is not the agent's own expectation is the person's: no look holds any more.
                if event.expected != true, event.state != nil { lastLook = nil }
            case "bridge":
                guard let id = event.bridge, let state = event.bridgeState,
                      let index = inventory.bridges.firstIndex(where: { $0.id == id }) else { continue }
                inventory.bridges[index].state = state
            case "look":
                lastLook = event.look
                if let hold = event.hold, inventory.holds[hold] == nil { inventory.holds[hold] = [] }
            case "released":
                lastLook = nil
                if let hold = event.hold { inventory.holds[hold] = nil }
            case "failed":
                // Not sent after its retries: what was expected of it will not come (§8).
                for fixture in fixtures(of: event.target ?? "") {
                    guard let index = inventory.fixtures.firstIndex(where: { $0.id == fixture.id }) else { continue }
                    inventory.fixtures[index].expected = nil
                }
            default:
                continue
            }
            inventory.revision = max(inventory.revision, event.seq)
        }
    }
}

extension LightState {
    /// `change` over this state; color and temperature are one mode (§3).
    func merged(_ change: LightState) -> LightState {
        var out = self
        if let on = change.on { out.on = on }
        if let brightness = change.brightness { out.brightness = brightness }
        if let xy = change.xy { out.xy = xy; out.mirek = nil }
        if let mirek = change.mirek { out.mirek = mirek; out.xy = nil }
        return out
    }

    /// This state without the fields a read just reported (color and temperature are one mode); nil when
    /// nothing is left.
    func without(_ read: LightState) -> LightState? {
        var out = self
        if read.on != nil { out.on = nil }
        if read.brightness != nil { out.brightness = nil }
        if read.xy != nil || read.mirek != nil { out.xy = nil; out.mirek = nil }
        return out == LightState() ? nil : out
    }
}

/// The arguments of the lights actions. Look ids and transitions never have `/`, and a target's id never has
/// `@` (contract §1), so both separators are unambiguous.
public enum LightsArgument {
    /// `relax`, `relax/slow` or `relax/1200`: the look, and the transition this control asks for (a same look
    /// can go slow on one pad and fast on another, §4). Without one, the look's own.
    public static func look(_ argument: String) -> (look: String, transition: LightsTransition?)? {
        let parts = argument.split(separator: "/", maxSplits: 1).map(String.init)
        guard let look = parts.first, !look.isEmpty else { return nil }
        guard parts.count == 2 else { return (look, nil) }
        if let ms = Int(parts[1]), (0...600_000).contains(ms) { return (look, .milliseconds(ms)) }
        return parts[1].isEmpty ? (look, nil) : (look, .id(parts[1]))
    }

    public static func step(_ target: String, up: Bool) -> String { target + (up ? "@up" : "@down") }

    /// `hue:room:sala@up` or `@down`.
    public static func step(_ argument: String) -> (target: String, up: Bool)? {
        guard let at = argument.lastIndex(of: "@") else { return nil }
        let target = String(argument[..<at]), direction = argument[argument.index(after: at)...]
        guard !target.isEmpty, direction == "up" || direction == "down" else { return nil }
        return (target, direction == "up")
    }

    /// Fixed steps of 25 % (L1; a fader comes in L3 with `range` and `curve`). Down from the lowest step
    /// stays at 1 %, never off: turning off is `lights.toggle`.
    public static let stepSize = 25.0
    public static func nextBrightness(from current: Double?, up: Bool) -> Double {
        guard let current else { return up ? stepSize : 1 }
        if up { return min(100, (floor(current / stepSize + 0.001) + 1) * stepSize) }
        return max(1, (ceil(current / stepSize - 0.001) - 1) * stepSize)
    }
}

/// What a lights action sends to the agent.
public enum LightsCommand: Equatable, Sendable {
    case look(String, transition: LightsTransition?)
    case set(target: String, LightState)

    /// For the session's `scene.ndjson`: what was asked, never an address.
    public var logFields: [String: SceneEventLog.Value] {
        switch self {
        case .look(let look, let transition):
            var fields: [String: SceneEventLog.Value] = ["look": .string(look)]
            switch transition {
            case .id(let id)?: fields["transition"] = .string(id)
            case .milliseconds(let ms)?: fields["ms"] = .int(Int64(ms))
            case nil: break
            }
            return fields
        case .set(let target, let state):
            var fields: [String: SceneEventLog.Value] = ["target": .string(target)]
            if let on = state.on { fields["on"] = .bool(on) }
            if let brightness = state.brightness { fields["brightness"] = .int(Int64(brightness.rounded())) }
            return fields
        }
    }
}

extension LightsSnapshot {
    /// The command for an action of Stalker's catalog, or nil when it does not apply now.
    public func command(_ action: String, argument: String?) -> LightsCommand? {
        guard let argument else { return nil }
        switch action {
        case StalkerAction.selectLook.id:
            guard let (look, transition) = LightsArgument.look(argument), view?.look(look) != nil else { return nil }
            return .look(look, transition: transition)
        case StalkerAction.toggleLights.id:
            guard !fixtures(of: argument).isEmpty else { return nil }
            // A light that is off comes back as it was: only `on` (§3, the brightness alone never turns it on).
            return .set(target: argument, LightState(on: !isOn(argument)))
        case StalkerAction.lightsBrightness.id:
            guard let (target, up) = LightsArgument.step(argument), !fixtures(of: target).isEmpty else { return nil }
            let next = LightsArgument.nextBrightness(from: brightness(target), up: up)
            return .set(target: target, LightState(on: true, brightness: next))
        default:
            return nil
        }
    }
}

extension LightsSnapshot {
    /// A lights argument in words: the look's title (and its transition), the target's name (and the step).
    public func argumentTitle(_ action: StalkerAction, _ argument: String) -> String? {
        switch action.argument {
        case .look?:
            guard let (id, transition) = LightsArgument.look(argument) else { return nil }
            let title = view?.look(id)?.title ?? id
            switch transition {
            case .id(let t)?: return "\(title) · \(view?.transitions.first { $0.id == t }?.title ?? t)"
            case .milliseconds(let ms)?: return "\(title) · \(ms) ms"
            case nil: return title
            }
        case .lightTarget?:
            return targetName(argument)
        case .lightStep?:
            guard let (target, up) = LightsArgument.step(argument) else { return nil }
            return "\(targetName(target) ?? target) \(up ? "+" : "−")"
        default:
            return nil
        }
    }
}

/// Sends a command through the agent. `app` is `stalker`; Stalker runs without a person's profile (`_`).
/// «EN EL AIRE» (L2): the look Stalker holds while it records (lights §6). Recording puts it with a hold;
/// stopping releases it slowly and the agent gives back what each light showed, unless the person changed
/// it meanwhile. A hold left by a Stalker that quit while recording is released when the agent shows it.
public enum OnAirLights {
    public static let hold = "stalker-recording"
    public enum Step: Equatable, Sendable { case put(String), release, none }

    /// What to do now: `holding` is whether Stalker or the agent says the hold is on.
    public static func step(recording: Bool, look: String?, holding: Bool) -> Step {
        if recording, let look, !look.isEmpty, !holding { return .put(look) }
        if !recording, holding { return .release }
        return .none
    }

    /// Sends a step to the agent: the look with Stalker's hold, or its release with «Lenta». A release the
    /// agent no longer has (it restarted, or someone released it) is not a problem.
    @discardableResult
    public static func run(_ step: Step, with client: LightsClient) async throws -> LightsResult? {
        switch step {
        case .put(let look):
            return try await client.setLook(look, app: LightsRunner.app, hold: hold)
        case .release:
            do { _ = try await client.release(hold: hold, transition: .slow) }
            catch let error as LightsError where error.code == "not_found" {}
            return nil
        case .none:
            return nil
        }
    }
}

public enum LightsRunner {
    public static let app = "stalker"

    /// What to tell the person about the targets the agent did not touch (§8): they stay as they are. Each
    /// by its name and, when the agent says why in words (a fixture it cannot write), with that.
    public static func skippedProblem(_ skipped: [LightsSkip], names: LightsSnapshot? = nil) -> String {
        "Sin cambio en " + skipped.map { skip in
            let name = names?.targetName(skip.target) ?? skip.target
            let why = skip.message.flatMap { $0.isEmpty ? nil : $0 } ?? (skip.reason == "not_found" ? "no existe" : "no se puede ahora")
            return "\(name) (\(why))"
        }.joined(separator: ", ")
    }

    @discardableResult
    public static func run(_ command: LightsCommand, with client: LightsClient, profileID: String? = nil) async throws -> LightsResult {
        switch command {
        case .look(let look, let transition):
            return try await client.setLook(look, app: app, profileID: profileID, transition: transition)
        case .set(let target, let state):
            return try await client.set(target, state, app: app, transition: .fast)
        }
    }
}

/// Colors for a pad: the agent's `preview`, computed again when an event changes a state, and the closest of
/// the colors a controller profile can draw (`MIDIColor`).
public enum LightColor {
    /// `#rrggbb` → 0…1 components.
    public static func rgb(_ hex: String) -> (r: Double, g: Double, b: Double)? {
        var text = hex.trimmingCharacters(in: .whitespaces)
        if text.hasPrefix("#") { text.removeFirst() }
        guard text.count == 6, let value = UInt32(text, radix: 16) else { return nil }
        return (Double(value >> 16 & 0xff) / 255, Double(value >> 8 & 0xff) / 255, Double(value & 0xff) / 255)
    }

    public static func hex(_ r: Double, _ g: Double, _ b: Double) -> String {
        func byte(_ v: Double) -> Int { Int((max(0, min(1, v)) * 255).rounded()) }
        return String(format: "#%02x%02x%02x", byte(r), byte(g), byte(b))
    }

    /// What a state shows: nil when off; from its color or temperature; else what it showed before.
    public static func preview(of state: LightState, keeping previous: String?) -> String? {
        guard state.on != false else { return nil }
        if let xy = state.xy, xy.count == 2 { return fromXY(xy[0], xy[1]) }
        if let mirek = state.mirek { return fromMirek(mirek) }
        return previous ?? (state.on == true ? "#ffffff" : nil)
    }

    /// CIE xy at full brightness to sRGB (Wide gamut D65), normalized to the brightest component.
    public static func fromXY(_ x: Double, _ y: Double) -> String {
        guard y > 0 else { return "#ffffff" }
        let Y = 1.0, X = Y / y * x, Z = Y / y * (1 - x - y)
        var r = X * 1.656492 - Y * 0.354851 - Z * 0.255038
        var g = -X * 0.707196 + Y * 1.655397 + Z * 0.036152
        var b = X * 0.051713 - Y * 0.121364 + Z * 1.011530
        func gamma(_ v: Double) -> Double { v <= 0.0031308 ? 12.92 * v : 1.055 * pow(v, 1 / 2.4) - 0.055 }
        r = gamma(max(0, r)); g = gamma(max(0, g)); b = gamma(max(0, b))
        let top = max(r, g, b, 1e-9)
        return hex(r / top, g / top, b / top)
    }

    /// A color temperature in mirek (153–500) to sRGB, by Tanner Helland's fit.
    public static func fromMirek(_ mirek: Int) -> String {
        let t = 1_000_000 / Double(max(153, min(500, mirek))) / 100
        let r = t <= 66 ? 255 : 329.698727446 * pow(t - 60, -0.1332047592)
        let g = t <= 66 ? 99.4708025861 * log(t) - 161.1195681661 : 288.1221695283 * pow(t - 60, -0.0755148492)
        let b = t >= 66 ? 255 : (t <= 19 ? 0 : 138.5177312231 * log(t - 10) - 305.0447927307)
        return hex(r / 255, g / 255, b / 255)
    }

    /// The closest of the nine a pad can show, next to the exact `rgb` (surface §4): the core's
    /// `MIDIColor.nearest`, so `color` and `rgb` agree in every app of the suite. nil: no color, or black.
    public static func nearest(_ hex: String) -> MIDIColor? {
        guard let rgb = MIDILight.RGB(hex: hex.lowercased()), max(rgb.red, rgb.green, rgb.blue) > 12 else { return nil }
        return MIDIColor.nearest(rgb)
    }
}

/// Edits of a library layer (§5), on the document as JSON: the agent validates and writes it.
public enum LightsLibraryEdit {
    public static func empty(_ layer: LightsLayer) -> [String: Any] {
        switch layer {
        case .suite: ["contract": "nu9ve-lights/1", "layer": "suite", "looks": [Any]()]
        case .app(let app): ["contract": "nu9ve-lights/1", "layer": "app", "app": app, "looks": [Any]()]
        case .profile(_, let app): ["contract": "nu9ve-lights/1", "layer": "profile", "app": app, "looks": [Any]()]
        }
    }

    /// A look id from a title: lowercase letters, digits and dashes, unique among `taken`.
    public static func id(for title: String, taken: Set<String>) -> String {
        let folded = title.folding(options: [.diacriticInsensitive, .caseInsensitive], locale: Locale(identifier: "es"))
        var slug = ""
        for scalar in folded.lowercased().unicodeScalars {
            if ("a"..."z").contains(Character(scalar)) || ("0"..."9").contains(Character(scalar)) { slug.unicodeScalars.append(scalar) }
            else if !slug.isEmpty, !slug.hasSuffix("-") { slug += "-" }
        }
        while slug.hasSuffix("-") { slug.removeLast() }
        slug = String((slug.isEmpty ? "look" : slug).prefix(40))
        var candidate = slug, n = 2
        while taken.contains(candidate) { candidate = "\(slug)-\(n)"; n += 1 }
        return candidate
    }

    /// What the reachable lights show now, as a look: one state per fixture (off is only off, §3).
    public static func look(id: String, title: String, from inventory: LightsInventory, color: String? = nil) -> [String: Any]? {
        let states: [[String: Any]] = inventory.fixtures.filter(\.reachable).prefix(64).compactMap { fixture in
            var state: [String: Any] = [:]
            let can = Set(fixture.capabilities)
            if fixture.state.on == false { state["on"] = false }
            else {
                state["on"] = true
                if can.contains("brightness"), let b = fixture.state.brightness { state["brightness"] = b }
                if can.contains("color"), let xy = fixture.state.xy { state["xy"] = xy }
                else if can.contains("temperature"), let m = fixture.state.mirek { state["mirek"] = m }
            }
            return ["target": fixture.id, "state": state]
        }
        guard !states.isEmpty else { return nil }
        var look: [String: Any] = ["id": id, "title": title, "states": states]
        if let color = color ?? inventory.fixtures.lazy.compactMap(\.preview).first { look["color"] = color }
        return look
    }

    public static func adding(_ look: [String: Any], to document: inout [String: Any]) {
        var looks = document["looks"] as? [[String: Any]] ?? []
        looks.removeAll { $0["id"] as? String == look["id"] as? String }
        looks.append(look)
        document["looks"] = looks
    }

    public static func removing(_ id: String, from document: inout [String: Any]) {
        var looks = document["looks"] as? [[String: Any]] ?? []
        looks.removeAll { $0["id"] as? String == id }
        document["looks"] = looks
        if var selection = document["selection"] as? [String: Any] {
            for key in ["show", "favorites"] { selection[key] = (selection[key] as? [String])?.filter { $0 != id } }
            document["selection"] = selection
        }
    }

    /// Favorites of the app layer: the ones that go first, in the Launchpad and the menu.
    public static func toggleFavorite(_ id: String, in document: inout [String: Any]) {
        var selection = document["selection"] as? [String: Any] ?? [:]
        var favorites = selection["favorites"] as? [String] ?? []
        if let index = favorites.firstIndex(of: id) { favorites.remove(at: index) } else { favorites.append(id) }
        selection["favorites"] = favorites
        if selection["show"] == nil { selection["show"] = [String]() }
        document["selection"] = selection
    }
}
