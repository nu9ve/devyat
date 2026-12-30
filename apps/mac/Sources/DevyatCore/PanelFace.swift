import Foundation

/// What the menu bar panel shows: one thing at a time.
public enum PanelFace: Equatable, Sendable {
    /// devyat cannot record yet: the permissions.
    case setup
    /// Choose what to record, and record.
    case ready
    /// From the countdown until the session is written.
    case recording
    /// The session just saved, until it is seen.
    case saved

    public init(busy: Bool, screenPermission: Bool, unseenSession: Bool) {
        self = busy ? .recording : unseenSession ? .saved : screenPermission ? .ready : .setup
    }
}

extension RecordingPreset {
    /// What would keep this preset from recording, known before the countdown. `microphone` is nil when macOS has not
    /// asked yet (it asks when the recording starts), and so is `connected` when the inputs have not been read.
    public func obstacle(screen: Bool, microphone: Bool?, connected: [String]?) -> RecordingObstacle? {
        if !screen { return .screenPermission }
        if captureMode == .window, windowApplicationBundleID == nil || windowTitle == nil { return .sourceMissing }
        guard microphoneEnabled else { return nil }
        if microphone == false { return .microphonePermission }
        if let microphoneDeviceID, let connected, !connected.contains(microphoneDeviceID) { return .microphoneMissing }
        return nil
    }

    /// The keys, clicks and clipboard this preset writes down, or nil when it writes none.
    public var inputSummary: String? {
        guard input.isEnabled else { return nil }
        var parts: [String] = []
        if input.keyboard != .off { parts.append(input.keyboard == .all ? "teclas y texto" : "atajos") }
        parts += [(input.clicks, "clics"), (input.scroll, "scroll"), (input.cursor, "cursor")].filter(\.0).map(\.1)
        if input.clipboard != .off { parts.append(input.clipboard == .preview ? "portapapeles con su texto" : "portapapeles") }
        let list = ListFormatter()
        list.locale = Locale(identifier: "es")
        let text = list.string(from: parts) ?? parts.joined(separator: ", ")
        return text.prefix(1).uppercased() + text.dropFirst()
    }
}

extension RecordingObstacle {
    public var message: String {
        switch self {
        case .screenPermission: "devyat necesita permiso para grabar la pantalla."
        case .microphonePermission: "devyat no tiene permiso para usar el micrófono."
        case .microphoneMissing: "El micrófono elegido no está conectado."
        case .sourceMissing: "Elige qué ventana grabar."
        }
    }
}
