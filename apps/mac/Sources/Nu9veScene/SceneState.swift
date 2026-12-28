import Foundation

/// What the scene is at one instant (design §4): pure data, changed only by `apply`.
public struct SceneState: Hashable, Sendable, Codable {
    /// Id of the active `ScenePreset`.
    public var scene: String
    /// The PiP layer of the active scene is shown.
    public var pipVisible: Bool
    /// Where the PiP sits; nil keeps the corner the scene's layer has.
    public var pipCorner: SceneCorner?

    public init(scene: String, pipVisible: Bool = true, pipCorner: SceneCorner? = nil) {
        self.scene = scene; self.pipVisible = pipVisible; self.pipCorner = pipCorner
    }

    /// What can change a scene. The app maps its catalog (menu, keys, controller) onto these.
    public enum Change: Hashable, Sendable {
        case select(String)
        case togglePiP
        case nextCorner
    }

    /// What happened, for the scene log (`scene.ndjson`); nil when nothing changed.
    public enum Event: Hashable, Sendable {
        case scene(id: String, transition: SceneTransition)
        case pip(visible: Bool, corner: SceneCorner)
    }

    /// Applies a change against the document. Unknown scenes and PiP changes in a scene without
    /// PiP do nothing.
    public mutating func apply(_ change: Change, in document: SceneDocument) -> Event? {
        switch change {
        case .select(let id):
            guard id != scene, let target = document.scene(id) else { return nil }
            scene = id
            return .scene(id: id, transition: target.transition)
        case .togglePiP:
            guard let current = document.scene(scene), let layer = current.layers.first(where: { $0.role == .pip }) else { return nil }
            pipVisible.toggle()
            return .pip(visible: pipVisible, corner: pipCorner ?? SceneLayout.corner(of: layer.rect))
        case .nextCorner:
            guard let current = document.scene(scene), let layer = current.layers.first(where: { $0.role == .pip }) else { return nil }
            let corner = (pipCorner ?? SceneLayout.corner(of: layer.rect)).next
            pipCorner = corner
            pipVisible = true
            return .pip(visible: true, corner: corner)
        }
    }

    /// A state that still fits the document (a scene that was removed falls back to the first).
    public func resolved(in document: SceneDocument) -> SceneState {
        guard document.scene(scene) == nil, let first = document.scenes.first else { return self }
        var state = self
        state.scene = first.id
        return state
    }
}

/// Where each layer lands, in pixels of the scene, and which part of its source it shows.
public struct SceneLayout: Equatable, Sendable {
    public struct Placement: Equatable, Sendable {
        public var layerIndex: Int
        public var source: SceneSourceRef
        /// Destination in scene pixels, origin top-left.
        public var destination: CGRect
        /// Part of the source to show, in 0…1 of the source (fill crops it, fit shows all of it).
        public var crop: CGRect
        /// Destination shrunk to the source's aspect (fit); equals `destination` for fill.
        public var content: CGRect
        public var radius: Double
        public var mirror: Bool
        public var opacity: Double
        /// Soft edge and shadow, as in `SceneLayer`.
        public var feather: Double = 0
        public var shadow: Double = 0
    }

    public var size: CGSize
    public var placements: [Placement]

    /// Margin of a moved PiP from the scene's edges, as a fraction of the shorter side.
    public static let pipMargin = 0.03

    /// `sourceSizes` gives each source's picture size; a source without one is drawn as if it had the
    /// layer's aspect (no crop).
    public init(scene: ScenePreset, state: SceneState, sourceSizes: [SceneSourceRef: CGSize] = [:]) {
        size = CGSize(width: scene.width, height: scene.height)
        var placements: [Placement] = []
        for (index, layer) in scene.layers.enumerated() {
            if layer.role == .pip && !state.pipVisible { continue }
            var rect = layer.rect
            if layer.role == .pip, let corner = state.pipCorner { rect = Self.move(rect, to: corner, aspect: size.width / size.height) }
            var destination = CGRect(x: rect.x * size.width, y: rect.y * size.height,
                                     width: rect.width * size.width, height: rect.height * size.height)
            var radius = layer.radius
            if layer.mask == .circle {
                // Square on the corner the layer sits in, so a PiP keeps its margin.
                destination = Self.square(destination, toward: Self.corner(of: rect))
                radius = 0.5
            }
            let source = sourceSizes[layer.source]
            var crop = CGRect(x: 0, y: 0, width: 1, height: 1)
            var content = destination
            if let source, source.width > 0, source.height > 0, destination.width > 0, destination.height > 0 {
                let sourceAspect = source.width / source.height
                let destinationAspect = destination.width / destination.height
                switch layer.fit {
                case .fill:
                    if sourceAspect > destinationAspect {
                        let width = destinationAspect / sourceAspect
                        crop = CGRect(x: (1 - width) / 2, y: 0, width: width, height: 1)
                    } else if sourceAspect < destinationAspect {
                        let height = sourceAspect / destinationAspect
                        crop = CGRect(x: 0, y: (1 - height) / 2, width: 1, height: height)
                    }
                case .fit:
                    if sourceAspect > destinationAspect {
                        let height = destination.width / sourceAspect
                        content = CGRect(x: destination.minX, y: destination.midY - height / 2, width: destination.width, height: height)
                    } else if sourceAspect < destinationAspect {
                        let width = destination.height * sourceAspect
                        content = CGRect(x: destination.midX - width / 2, y: destination.minY, width: width, height: destination.height)
                    }
                }
            }
            placements.append(Placement(layerIndex: index, source: layer.source, destination: destination, crop: crop,
                                        content: content, radius: radius, mirror: layer.mirror, opacity: layer.opacity,
                                        feather: layer.feather, shadow: layer.shadow))
        }
        self.placements = placements
    }

    /// The largest square inside `rect`, against the side of `corner`.
    public static func square(_ rect: CGRect, toward corner: SceneCorner) -> CGRect {
        let side = min(rect.width, rect.height)
        let x = (corner == .topLeft || corner == .bottomLeft) ? rect.minX : rect.maxX - side
        let y = (corner == .topLeft || corner == .topRight) ? rect.minY : rect.maxY - side
        return CGRect(x: x, y: y, width: side, height: side)
    }

    /// The corner a rectangle is closest to.
    public static func corner(of rect: SceneRect) -> SceneCorner {
        let left = rect.x + rect.width / 2 < 0.5, top = rect.y + rect.height / 2 < 0.5
        switch (top, left) {
        case (true, true): return .topLeft
        case (true, false): return .topRight
        case (false, false): return .bottomRight
        case (false, true): return .bottomLeft
        }
    }

    /// The same rectangle in another corner, with an even margin in pixels on both axes.
    public static func move(_ rect: SceneRect, to corner: SceneCorner, aspect: Double) -> SceneRect {
        let marginX = aspect >= 1 ? pipMargin / aspect : pipMargin
        let marginY = aspect >= 1 ? pipMargin : pipMargin * aspect
        let x = (corner == .topLeft || corner == .bottomLeft) ? marginX : 1 - marginX - rect.width
        let y = (corner == .topLeft || corner == .topRight) ? marginY : 1 - marginY - rect.height
        return SceneRect(max(0, x), max(0, y), rect.width, rect.height)
    }
}
