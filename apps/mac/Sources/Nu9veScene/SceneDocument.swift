import Foundation

// A scene as data, and the live state of a scene window. Knows no app: an app passes its own file,
// sources and actions. Provisional here until a second app (Clipper reads the same layout) takes it
// to nu9ve/core as `Nu9veScene`.

/// Where a layer's picture comes from.
public enum SceneSourceRef: Hashable, Sendable, Codable {
    /// A display by its UUID; nil is the main display.
    case screen(display: String?)
    /// A camera by its `AVCaptureDevice.uniqueID`; nil is the default camera.
    case camera(uniqueID: String?)
    /// A generated background by id (`black`, `canvas`, a color `#rrggbb`).
    case background(id: String)

    private enum Kind: String, CodingKey { case screen, camera, background }
    private enum Field: String, CodingKey { case display, uniqueID, id }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: Kind.self)
        guard let kind = container.allKeys.first, container.allKeys.count == 1 else {
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "One source kind per layer."))
        }
        let fields = try container.nestedContainer(keyedBy: Field.self, forKey: kind)
        switch kind {
        case .screen: self = .screen(display: try fields.decodeIfPresent(String.self, forKey: .display))
        case .camera: self = .camera(uniqueID: try fields.decodeIfPresent(String.self, forKey: .uniqueID))
        case .background: self = .background(id: try fields.decode(String.self, forKey: .id))
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: Kind.self)
        switch self {
        case .screen(let display):
            var fields = container.nestedContainer(keyedBy: Field.self, forKey: .screen)
            try fields.encodeIfPresent(display, forKey: .display)
        case .camera(let uniqueID):
            var fields = container.nestedContainer(keyedBy: Field.self, forKey: .camera)
            try fields.encodeIfPresent(uniqueID, forKey: .uniqueID)
        case .background(let id):
            var fields = container.nestedContainer(keyedBy: Field.self, forKey: .background)
            try fields.encode(id, forKey: .id)
        }
    }

    public var isCamera: Bool { if case .camera = self { true } else { false } }
}

/// A rectangle in 0…1 of the scene, origin top-left.
public struct SceneRect: Hashable, Sendable, Codable {
    public var x, y, width, height: Double
    public init(_ x: Double, _ y: Double, _ width: Double, _ height: Double) {
        self.x = x; self.y = y; self.width = width; self.height = height
    }
    public init(from decoder: any Decoder) throws {
        var container = try decoder.unkeyedContainer()
        self.init(try container.decode(Double.self), try container.decode(Double.self),
                  try container.decode(Double.self), try container.decode(Double.self))
    }
    public func encode(to encoder: any Encoder) throws {
        var container = encoder.unkeyedContainer()
        try container.encode(x); try container.encode(y); try container.encode(width); try container.encode(height)
    }
    public static let full = SceneRect(0, 0, 1, 1)
    var isValid: Bool {
        [x, y, width, height].allSatisfy(\.isFinite) && width > 0 && height > 0
            && x >= 0 && y >= 0 && x + width <= 1.000_001 && y + height <= 1.000_001
    }
}

public enum SceneCorner: String, Hashable, Sendable, Codable, CaseIterable {
    case topLeft, topRight, bottomRight, bottomLeft
    /// Clockwise, the order `pip.corner.next` walks.
    public var next: SceneCorner {
        let all = Self.allCases
        return all[(all.firstIndex(of: self)! + 1) % all.count]
    }
}

public struct SceneLayer: Hashable, Sendable, Codable {
    public enum Fit: String, Hashable, Sendable, Codable { case fill, fit }
    public enum Role: String, Hashable, Sendable, Codable { case pip }
    /// The layer's outline: a rectangle (with `radius` for rounded corners) or a circle, which makes
    /// the layer square on its own corner and crops the source to it.
    public enum Mask: String, Hashable, Sendable, Codable, CaseIterable { case rect, circle }

    public var source: SceneSourceRef
    public var rect: SceneRect
    public var fit: Fit
    /// `pip` is what the PiP actions move and hide.
    public var role: Role?
    /// Corner radius as a fraction of the layer's shorter side (0…0.5).
    public var radius: Double
    public var mirror: Bool
    public var opacity: Double
    public var mask: Mask
    /// Soft edge, as a fraction of the layer's shorter side (0…0.25): 0 is a sharp edge.
    public var feather: Double
    /// Drop shadow strength (0…1): 0 is none.
    public var shadow: Double

    public init(source: SceneSourceRef, rect: SceneRect = .full, fit: Fit = .fill, role: Role? = nil,
                radius: Double = 0, mirror: Bool = false, opacity: Double = 1, mask: Mask = .rect,
                feather: Double = 0, shadow: Double = 0) {
        self.source = source; self.rect = rect; self.fit = fit; self.role = role
        self.radius = radius; self.mirror = mirror; self.opacity = opacity
        self.mask = mask; self.feather = feather; self.shadow = shadow
    }

    /// Valid ranges, checked by `SceneDocument.validate`.
    public static let featherRange = 0.0...0.25
    public static let shadowRange = 0.0...1.0

    private enum Key: String, CodingKey { case source, rect, fit, role, radius, mirror, opacity, mask, feather, shadow }
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        source = try c.decode(SceneSourceRef.self, forKey: .source)
        rect = try c.decodeIfPresent(SceneRect.self, forKey: .rect) ?? .full
        fit = try c.decodeIfPresent(Fit.self, forKey: .fit) ?? .fill
        role = try c.decodeIfPresent(Role.self, forKey: .role)
        radius = try c.decodeIfPresent(Double.self, forKey: .radius) ?? 0
        mirror = try c.decodeIfPresent(Bool.self, forKey: .mirror) ?? false
        opacity = try c.decodeIfPresent(Double.self, forKey: .opacity) ?? 1
        mask = try c.decodeIfPresent(Mask.self, forKey: .mask) ?? .rect
        feather = try c.decodeIfPresent(Double.self, forKey: .feather) ?? 0
        shadow = try c.decodeIfPresent(Double.self, forKey: .shadow) ?? 0
    }
    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        try c.encode(source, forKey: .source)
        try c.encode(rect, forKey: .rect)
        try c.encode(fit, forKey: .fit)
        try c.encodeIfPresent(role, forKey: .role)
        if radius != 0 { try c.encode(radius, forKey: .radius) }
        if mirror { try c.encode(mirror, forKey: .mirror) }
        if opacity != 1 { try c.encode(opacity, forKey: .opacity) }
        if mask != .rect { try c.encode(mask, forKey: .mask) }
        if feather != 0 { try c.encode(feather, forKey: .feather) }
        if shadow != 0 { try c.encode(shadow, forKey: .shadow) }
    }
}

public struct SceneTransition: Hashable, Sendable, Codable {
    public enum Kind: String, Hashable, Sendable, Codable { case cut, fade }
    public var kind: Kind
    public var ms: Int
    public init(kind: Kind, ms: Int = 0) { self.kind = kind; self.ms = ms }
    public static let cut = SceneTransition(kind: .cut)
    public var seconds: Double { kind == .cut ? 0 : Double(max(0, min(ms, 5_000))) / 1000 }

    private enum Key: String, CodingKey { case kind, ms }
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        kind = try c.decode(Kind.self, forKey: .kind)
        ms = try c.decodeIfPresent(Int.self, forKey: .ms) ?? 0
    }
}

/// The look a scene asks for when it is chosen (nu9ve-lights-v1 §4): its id and, optionally, the transition
/// (`cut`, `fast`, `slow`, another the app sees, or milliseconds as text). The app puts it through the
/// suite's agent; a scene with lights works the same without them.
public struct SceneLights: Hashable, Sendable, Codable {
    public var look: String
    public var transition: String?
    public init(look: String, transition: String? = nil) { self.look = look; self.transition = transition }
    /// The argument of a look action: `look` or `look/transition`.
    public var argument: String { transition.map { "\(look)/\($0)" } ?? look }
    var isValid: Bool {
        look.wholeMatch(of: /[a-z0-9][a-z0-9-]{0,47}/) != nil
            && (transition.map { $0.wholeMatch(of: /[a-z0-9][a-z0-9-]{0,47}/) != nil } ?? true)
    }
}

/// One scene: a fixed canvas and its layers, back to front.
public struct ScenePreset: Hashable, Sendable, Codable, Identifiable {
    public var id: String
    public var name: String
    public var size: [Int]
    public var layers: [SceneLayer]
    public var transition: SceneTransition
    /// Optional: the look to put when this scene is chosen.
    public var lights: SceneLights?

    public init(id: String, name: String, size: [Int] = [1920, 1080], layers: [SceneLayer], transition: SceneTransition = .cut,
                lights: SceneLights? = nil) {
        self.id = id; self.name = name; self.size = size; self.layers = layers; self.transition = transition; self.lights = lights
    }

    private enum Key: String, CodingKey { case id, name, size, layers, transition, lights }
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        size = try c.decodeIfPresent([Int].self, forKey: .size) ?? [1920, 1080]
        layers = try c.decode([SceneLayer].self, forKey: .layers)
        transition = try c.decodeIfPresent(SceneTransition.self, forKey: .transition) ?? .cut
        lights = try c.decodeIfPresent(SceneLights.self, forKey: .lights)
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        try c.encode(id, forKey: .id)
        try c.encode(name, forKey: .name)
        try c.encode(size, forKey: .size)
        try c.encode(layers, forKey: .layers)
        try c.encode(transition, forKey: .transition)
        try c.encodeIfPresent(lights, forKey: .lights)
    }

    public var width: Int { size.first ?? 1920 }
    public var height: Int { size.count > 1 ? size[1] : 1080 }
    public var hasPiP: Bool { layers.contains { $0.role == .pip } }
    public var sources: Set<SceneSourceRef> { Set(layers.map(\.source)) }
}

/// `scenes.json`: the person's scenes, versioned. An unknown version is kept and never rewritten.
public struct SceneDocument: Hashable, Sendable, Codable {
    public static let schemaVersion = 1
    public var schemaVersion: Int
    public var scenes: [ScenePreset]

    public init(scenes: [ScenePreset]) { schemaVersion = Self.schemaVersion; self.scenes = scenes }

    public enum Problem: Error, Equatable, Sendable, CustomStringConvertible {
        case unsupportedVersion(Int), empty, badID(String), duplicateID(String), badName(String)
        case badSize(String), noLayers(String), badRect(String), badValue(String), twoPiPs(String), badLights(String)
        public var description: String {
            switch self {
            case .unsupportedVersion(let v): "Versión de escenas \(v) no admitida."
            case .empty: "No hay escenas."
            case .badID(let id): "Id de escena inválido: «\(id)» (minúsculas, números y guiones)."
            case .duplicateID(let id): "Id de escena repetido: \(id)."
            case .badName(let id): "La escena \(id) no tiene nombre."
            case .badSize(let id): "Tamaño inválido en \(id) (entre 320 y 7680 px)."
            case .noLayers(let id): "La escena \(id) no tiene capas."
            case .badRect(let id): "Un rectángulo de \(id) sale de 0…1."
            case .badValue(let id): "Radio, opacidad, borde suave o sombra fuera de rango en \(id)."
            case .twoPiPs(let id): "La escena \(id) tiene más de una capa pip."
            case .badLights(let id): "El look de \(id) no es un id válido (minúsculas, números y guiones)."
            }
        }
    }

    public func validate() throws {
        guard schemaVersion == Self.schemaVersion else { throw Problem.unsupportedVersion(schemaVersion) }
        guard !scenes.isEmpty, scenes.count <= 64 else { throw Problem.empty }
        var seen = Set<String>()
        for scene in scenes {
            guard scene.id.wholeMatch(of: /[a-z0-9][a-z0-9-]{0,47}/) != nil else { throw Problem.badID(scene.id) }
            guard seen.insert(scene.id).inserted else { throw Problem.duplicateID(scene.id) }
            guard !scene.name.trimmingCharacters(in: .whitespaces).isEmpty, scene.name.count <= 64 else { throw Problem.badName(scene.id) }
            guard scene.size.count == 2, scene.size.allSatisfy({ (320...7680).contains($0) }) else { throw Problem.badSize(scene.id) }
            guard !scene.layers.isEmpty, scene.layers.count <= 16 else { throw Problem.noLayers(scene.id) }
            guard scene.layers.allSatisfy({ $0.rect.isValid }) else { throw Problem.badRect(scene.id) }
            guard scene.layers.allSatisfy({ (0...0.5).contains($0.radius) && (0...1).contains($0.opacity)
                && SceneLayer.featherRange.contains($0.feather) && SceneLayer.shadowRange.contains($0.shadow) }) else {
                throw Problem.badValue(scene.id)
            }
            guard scene.layers.filter({ $0.role == .pip }).count <= 1 else { throw Problem.twoPiPs(scene.id) }
            guard scene.lights?.isValid ?? true else { throw Problem.badLights(scene.id) }
        }
    }

    public static func decode(_ data: Data) throws -> SceneDocument {
        struct Version: Decodable { var schemaVersion: Int }
        let version = try JSONDecoder().decode(Version.self, from: data).schemaVersion
        guard version == schemaVersion else { throw Problem.unsupportedVersion(version) }
        let document = try JSONDecoder().decode(SceneDocument.self, from: data)
        try document.validate()
        return document
    }

    public func encoded() throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        return try encoder.encode(self)
    }

    public func scene(_ id: String) -> ScenePreset? { scenes.first { $0.id == id } }
}
