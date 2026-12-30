import Foundation

public enum VideoCodec: String, Codable, CaseIterable, Sendable {
    case h264, hevc
}

public enum CaptureMode: String, Codable, CaseIterable, Sendable {
    case display, window, region
}

public struct CaptureRegion: Codable, Equatable, Sendable {
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double

    public init(x: Double = 0, y: Double = 0, width: Double = 1280, height: Double = 720) {
        self.x = x; self.y = y; self.width = width; self.height = height
    }

    public func validate() throws {
        guard [x, y, width, height].allSatisfy(\.isFinite), x >= 0, y >= 0, width >= 16, height >= 16 else {
            throw RecorderError.invalidConfiguration("La región debe tener coordenadas positivas y medir al menos 16 × 16 puntos.")
        }
    }
}

/// A named crop over the primary screen track. Metadata only: never encoded a second time.
public struct Canvas: Codable, Equatable, Identifiable, Sendable {
    public var id: UUID
    public var name: String
    /// Normalized 0...1, top-left origin, relative to the primary screen track.
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double

    public init(id: UUID = UUID(), name: String = "Vista", x: Double = 0, y: Double = 0, width: Double = 0.5, height: Double = 0.5) {
        self.id = id; self.name = name; self.x = x; self.y = y; self.width = width; self.height = height
    }

    public func validate() throws {
        let tolerance = 1e-6
        guard !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, name.count <= 60,
              [x, y, width, height].allSatisfy(\.isFinite), x >= 0, y >= 0, width > 0.01, height > 0.01,
              x + width <= 1 + tolerance, y + height <= 1 + tolerance else {
            throw RecorderError.invalidConfiguration("Cada vista necesita nombre y un rectángulo normalizado dentro de 0…1.")
        }
    }
}

/// Which computer audio reaches the recording. `all` uses ScreenCaptureKit; the
/// app-scoped modes use a Core Audio process tap resolved when recording starts.
public enum SystemAudioScope: String, Codable, CaseIterable, Sendable {
    case all, onlyApps, excludeApps
}

public enum KeyboardCapture: String, Codable, CaseIterable, Sendable {
    case off, shortcuts, all
}

/// What is recorded when something is copied, cut or pasted.
public enum ClipboardCapture: String, Codable, CaseIterable, Sendable {
    case off
    /// Kind (text/files/url/image), text length, file names and extensions. Never text content.
    case names
    /// Also a short single-line preview of copied text (secret-looking text is still withheld).
    case preview
}

/// Opt-in input log. Each signal can be turned on separately.
public struct InputCaptureSettings: Codable, Equatable, Sendable {
    public var keyboard: KeyboardCapture
    public var clicks: Bool
    public var scroll: Bool
    /// Cursor position (≤ 60 Hz, only when it moves).
    public var cursor: Bool
    public var clipboard: ClipboardCapture
    /// Nothing is logged while one of these apps is frontmost.
    public var excludedBundleIDs: [String]

    public static let defaultExclusions = [
        "com.1password.1password", "com.agilebits.onepassword7", "com.bitwarden.desktop",
        "com.apple.keychainaccess", "com.apple.Passwords"
    ]

    public init(keyboard: KeyboardCapture = .off, clicks: Bool = false, scroll: Bool = false, cursor: Bool = false,
                clipboard: ClipboardCapture = .off, excludedBundleIDs: [String] = InputCaptureSettings.defaultExclusions) {
        self.keyboard = keyboard; self.clicks = clicks; self.scroll = scroll; self.cursor = cursor
        self.clipboard = clipboard; self.excludedBundleIDs = excludedBundleIDs
    }

    /// Clicks, scroll and cursor together (the single "mouse" switch of 0.3.0).
    public init(keyboard: KeyboardCapture, mouse: Bool, clipboard: ClipboardCapture = .off,
                excludedBundleIDs: [String] = InputCaptureSettings.defaultExclusions) {
        self.init(keyboard: keyboard, clicks: mouse, scroll: mouse, cursor: mouse, clipboard: clipboard, excludedBundleIDs: excludedBundleIDs)
    }

    public var mouse: Bool { clicks || scroll || cursor }
    public var isEnabled: Bool { keyboard != .off || mouse || clipboard != .off }

    private enum CodingKeys: String, CodingKey { case keyboard, clicks, scroll, cursor, clipboard, excludedBundleIDs, mouse }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let legacyMouse = try c.decodeIfPresent(Bool.self, forKey: .mouse) ?? false
        keyboard = try c.decodeIfPresent(KeyboardCapture.self, forKey: .keyboard) ?? .off
        clicks = try c.decodeIfPresent(Bool.self, forKey: .clicks) ?? legacyMouse
        scroll = try c.decodeIfPresent(Bool.self, forKey: .scroll) ?? legacyMouse
        cursor = try c.decodeIfPresent(Bool.self, forKey: .cursor) ?? legacyMouse
        clipboard = try c.decodeIfPresent(ClipboardCapture.self, forKey: .clipboard) ?? .off
        excludedBundleIDs = try c.decodeIfPresent([String].self, forKey: .excludedBundleIDs) ?? Self.defaultExclusions
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(keyboard, forKey: .keyboard)
        try c.encode(clicks, forKey: .clicks); try c.encode(scroll, forKey: .scroll); try c.encode(cursor, forKey: .cursor)
        try c.encode(clipboard, forKey: .clipboard)
        try c.encode(excludedBundleIDs, forKey: .excludedBundleIDs)
    }
}

public enum VoiceLevelMode: String, Codable, CaseIterable, Sendable {
    /// mic.wav keeps the recorded level.
    case off
    /// Fixed gain; meters and preview show exactly what mic.wav will contain.
    case manual
    /// At stop, one constant gain brings the speech level to `targetDB` (two passes).
    case auto
}

/// How mic.wav is rendered from sources/mic*.mov. The source files are never processed.
public struct VoiceProcessing: Codable, Equatable, Sendable {
    /// 0-based device input (0 = input 1) rendered as mono; nil keeps every channel as delivered.
    public var channel: Int?
    public var level: VoiceLevelMode
    public var gainDB: Double
    public var targetDB: Double
    /// Peak limiter with a -1 dBFS ceiling, applied after the gain.
    public var limiter: Bool

    public static let ceilingDB = -1.0
    public static let gainRange = -12.0...36.0
    public static let targetRange = -24.0...(-6.0)

    public init(channel: Int? = nil, level: VoiceLevelMode = .off, gainDB: Double = 0, targetDB: Double = -12, limiter: Bool = true) {
        self.channel = channel; self.level = level; self.gainDB = gainDB; self.targetDB = targetDB; self.limiter = limiter
    }

    /// True when mic.wav differs from a plain copy of the source.
    public var isActive: Bool { channel != nil || level != .off }

    public func validate() throws {
        guard (channel ?? 0) >= 0, (channel ?? 0) < 64, gainDB.isFinite, Self.gainRange.contains(gainDB),
              targetDB.isFinite, Self.targetRange.contains(targetDB) else {
            throw RecorderError.invalidConfiguration("Procesamiento de voz fuera de rango (entrada, ganancia o nivel objetivo).")
        }
    }
}

public struct RecordingPreset: Codable, Equatable, Identifiable, Sendable {
    public var id: UUID
    public var name: String
    public var captureMode: CaptureMode
    // Display UUID persists across reconnects; ephemeral window IDs never do.
    public var displayUUID: String?
    /// Extra displays recorded simultaneously in display mode, one file each.
    public var additionalDisplayUUIDs: [String]
    public var windowApplicationBundleID: String?
    public var windowTitle: String?
    public var region: CaptureRegion
    public var canvases: [Canvas]
    public var microphoneEnabled: Bool
    public var microphoneDeviceID: String?
    public var microphonePurpose: MicrophonePurpose
    public var voice: VoiceProcessing
    public var systemAudioEnabled: Bool
    public var systemAudioScope: SystemAudioScope
    public var systemAudioBundleIDs: [String]
    public var codec: VideoCodec
    public var framesPerSecond: Int
    public var maximumDimension: Int
    public var videoBitrateMbps: Int
    public var showsCursor: Bool
    /// Bakes click marks into the video. Costlier (BGRA capture) and not clean; the input log is preferred.
    public var showsMouseClicks: Bool
    public var input: InputCaptureSettings
    public var compressAudioBackups: Bool
    /// Keeps every input of a multi-input interface in `sources/mic*.mov`. Off by default: the
    /// backup holds only the voice input (`voice.channel`), ~1/6 of the space on a 6-input box.
    public var backupAllInputs: Bool
    public var countdownSeconds: Int

    public static let countdownChoices = [0, 3, 5, 10]

    public var activeAdditionalDisplays: [String] { captureMode == .display ? additionalDisplayUUIDs : [] }

    public init(id: UUID = UUID(), name: String = "Clean") {
        self.id = id; self.name = name
        captureMode = .display; additionalDisplayUUIDs = []; region = CaptureRegion(); canvases = []
        microphoneEnabled = true; microphonePurpose = .voice; voice = VoiceProcessing()
        systemAudioEnabled = true; systemAudioScope = .all; systemAudioBundleIDs = []
        codec = .h264; framesPerSecond = 30; maximumDimension = 3840
        videoBitrateMbps = 24; showsCursor = true; showsMouseClicks = false
        input = InputCaptureSettings(); countdownSeconds = 0; compressAudioBackups = false
        backupAllInputs = false
    }

    /// The single device input `sources/mic*.mov` keeps, or nil to keep every input as delivered.
    public var microphoneBackupInput: Int? { backupAllInputs ? nil : voice.channel }

    private enum CodingKeys: String, CodingKey {
        case id, name, captureMode, displayUUID, additionalDisplayUUIDs, windowApplicationBundleID, windowTitle
        case region, canvases, microphoneEnabled, microphoneDeviceID, microphonePurpose, voice
        case systemAudioEnabled, systemAudioScope, systemAudioBundleIDs, codec, framesPerSecond
        case maximumDimension, videoBitrateMbps, showsCursor, showsMouseClicks, input, countdownSeconds, compressAudioBackups, backupAllInputs
    }

    /// Presets written by 0.2 lack the newer keys; they decode with the defaults above.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let defaults = RecordingPreset()
        id = try c.decode(UUID.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        captureMode = try c.decode(CaptureMode.self, forKey: .captureMode)
        displayUUID = try c.decodeIfPresent(String.self, forKey: .displayUUID)
        additionalDisplayUUIDs = try c.decodeIfPresent([String].self, forKey: .additionalDisplayUUIDs) ?? []
        windowApplicationBundleID = try c.decodeIfPresent(String.self, forKey: .windowApplicationBundleID)
        windowTitle = try c.decodeIfPresent(String.self, forKey: .windowTitle)
        region = try c.decode(CaptureRegion.self, forKey: .region)
        canvases = try c.decodeIfPresent([Canvas].self, forKey: .canvases) ?? []
        microphoneEnabled = try c.decode(Bool.self, forKey: .microphoneEnabled)
        microphoneDeviceID = try c.decodeIfPresent(String.self, forKey: .microphoneDeviceID)
        microphonePurpose = try c.decodeIfPresent(MicrophonePurpose.self, forKey: .microphonePurpose) ?? defaults.microphonePurpose
        voice = try c.decodeIfPresent(VoiceProcessing.self, forKey: .voice) ?? VoiceProcessing()
        systemAudioEnabled = try c.decode(Bool.self, forKey: .systemAudioEnabled)
        systemAudioScope = try c.decodeIfPresent(SystemAudioScope.self, forKey: .systemAudioScope) ?? .all
        systemAudioBundleIDs = try c.decodeIfPresent([String].self, forKey: .systemAudioBundleIDs) ?? []
        codec = try c.decode(VideoCodec.self, forKey: .codec)
        framesPerSecond = try c.decode(Int.self, forKey: .framesPerSecond)
        maximumDimension = try c.decode(Int.self, forKey: .maximumDimension)
        videoBitrateMbps = try c.decode(Int.self, forKey: .videoBitrateMbps)
        showsCursor = try c.decode(Bool.self, forKey: .showsCursor)
        showsMouseClicks = try c.decodeIfPresent(Bool.self, forKey: .showsMouseClicks) ?? false
        input = try c.decodeIfPresent(InputCaptureSettings.self, forKey: .input) ?? InputCaptureSettings()
        compressAudioBackups = try c.decodeIfPresent(Bool.self, forKey: .compressAudioBackups) ?? false
        backupAllInputs = try c.decodeIfPresent(Bool.self, forKey: .backupAllInputs) ?? false
        countdownSeconds = try c.decodeIfPresent(Int.self, forKey: .countdownSeconds) ?? 0
    }

    public func validate(requireTarget: Bool = true) throws {
        guard !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, name.count <= 100 else {
            throw RecorderError.invalidConfiguration("El preset necesita un nombre de hasta 100 caracteres.")
        }
        guard [24, 25, 30, 50, 60].contains(framesPerSecond),
              (640...7680).contains(maximumDimension), (2...120).contains(videoBitrateMbps) else {
            throw RecorderError.invalidConfiguration("Resolución, cuadros por segundo o bitrate fuera del rango permitido.")
        }
        // The hardware H.264 encoders top out around 4096 px; HEVC goes further.
        // A software fallback would silently burn CPU, so the preset refuses it.
        guard codec == .hevc || maximumDimension <= 4096 else {
            throw RecorderError.invalidConfiguration("H.264 por hardware admite hasta 4096 px. Usa HEVC o reduce la dimensión máxima.")
        }
        guard Self.countdownChoices.contains(countdownSeconds) else {
            throw RecorderError.invalidConfiguration("Cuenta regresiva no válida.")
        }
        if captureMode == .region { try region.validate() }
        try voice.validate()
        if captureMode == .window && requireTarget {
            guard let app = windowApplicationBundleID, !app.isEmpty,
                  let title = windowTitle, !title.isEmpty else {
                throw RecorderError.blocked(.sourceMissing, "Elige qué ventana grabar.")
            }
        }
        guard additionalDisplayUUIDs.count <= 3, Set(additionalDisplayUUIDs).count == additionalDisplayUUIDs.count,
              additionalDisplayUUIDs.allSatisfy({ !$0.isEmpty }) else {
            throw RecorderError.invalidConfiguration("Se pueden añadir hasta 3 pantallas adicionales distintas.")
        }
        // Extra displays are kept in the preset but only used in display mode.
        if captureMode == .display, let primary = displayUUID, additionalDisplayUUIDs.contains(primary) {
            throw RecorderError.invalidConfiguration("La pantalla principal no puede repetirse como adicional.")
        }
        guard canvases.count <= 12, Set(canvases.map(\.id)).count == canvases.count else {
            throw RecorderError.invalidConfiguration("Hasta 12 vistas con identificadores únicos.")
        }
        for canvas in canvases { try canvas.validate() }
        guard systemAudioBundleIDs.count <= 50, input.excludedBundleIDs.count <= 50 else {
            throw RecorderError.invalidConfiguration("Demasiadas apps en la lista.")
        }
        if requireTarget, systemAudioEnabled, systemAudioScope == .onlyApps, systemAudioBundleIDs.isEmpty {
            throw RecorderError.invalidConfiguration("Elige al menos una app para “sólo audio de estas apps”.")
        }
    }
}

public enum MicrophonePurpose: String, Codable, CaseIterable, Sendable {
    case voice, syncReference
}

/// What keeps a recording from starting that the person can fix, so the message comes with its way out.
public enum RecordingObstacle: Equatable, Sendable {
    case screenPermission, microphonePermission
    /// The preset's microphone is not connected.
    case microphoneMissing
    /// No window was chosen, or the window or display of the preset is not there.
    case sourceMissing
}

public enum RecorderError: LocalizedError, Sendable {
    /// The recording did not start, and nothing was written.
    case blocked(RecordingObstacle, String)
    case invalidConfiguration(String)
    case storage(String)
    case capture(String)
    /// The new bytes already replaced the destination (the rename happened), but syncing its
    /// folder failed: they may be visible without being durable (nu9ve-fs-v1 §1).
    case renamedNotDurable(String)

    public var errorDescription: String? {
        switch self {
        case .invalidConfiguration(let message), .storage(let message), .capture(let message),
             .renamedNotDurable(let message), .blocked(_, let message): message
        }
    }

    public var obstacle: RecordingObstacle? { if case .blocked(let obstacle, _) = self { obstacle } else { nil } }
}

public enum VideoGeometry {
    public static func dimensions(width: Double, height: Double, maximum: Int) throws -> (width: Int, height: Int) {
        guard width.isFinite, height.isFinite, width >= 16, height >= 16, maximum >= 16 else {
            throw RecorderError.invalidConfiguration("La fuente no tiene dimensiones válidas.")
        }
        let scale = min(1, Double(maximum) / max(width, height))
        let w = max(2, Int((width * scale / 2).rounded(.down)) * 2)
        let h = max(2, Int((height * scale / 2).rounded(.down)) * 2)
        return (w, h)
    }
}
