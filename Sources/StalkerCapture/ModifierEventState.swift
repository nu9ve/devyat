import StalkerCore

/// Only flagsChanged for virtual key 63 proves a physical Fn transition.
/// Ordinary navigation/F-key flags can contain an implicit Fn bit.
struct ModifierEventState {
    private var last: [String]?
    private var functionDown = false
    private static let names = [54: "cmd", 55: "cmd", 56: "shift", 60: "shift",
                                58: "opt", 61: "opt", 59: "ctrl", 62: "ctrl", 63: "fn"]

    mutating func update(t: Int64, code: Int, mods raw: [String]) -> InputEvent? {
        if code == 63 { functionDown = raw.contains("fn") }
        let mods = KeyNames.modifierOrder.filter { $0 == "fn" ? functionDown : raw.contains($0) }
        guard mods != last else { return nil }
        let previous = last ?? []
        last = mods
        var event = InputEvent(t: t, type: .mods)
        event.mods = mods // [] explicitly releases all tracked modifiers.
        if let name = Self.names[code], previous.contains(name) != mods.contains(name) {
            event.code = code; event.key = name
            event.phase = mods.contains(name) ? "down" : "up"
        }
        return event
    }
}
