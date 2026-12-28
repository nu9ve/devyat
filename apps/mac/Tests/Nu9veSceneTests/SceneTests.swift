import AVFoundation
import CoreVideo
import Foundation
import Metal
import Testing
@testable import Nu9veScene

private let pipScene = ScenePreset(id: "pantalla-pip", name: "Pantalla + PiP", layers: [
    SceneLayer(source: .screen(display: nil)),
    SceneLayer(source: .camera(uniqueID: nil), rect: SceneRect(0.72, 0.70, 0.25, 0.25), role: .pip, radius: 0.1, mirror: true),
], transition: SceneTransition(kind: .fade, ms: 250))
private let cameraScene = ScenePreset(id: "camara", name: "Cámara", layers: [SceneLayer(source: .camera(uniqueID: "abc"))])
private let document = SceneDocument(scenes: [pipScene, cameraScene])

@Suite struct SceneDocumentTests {
    @Test func theDesignExampleDecodes() throws {
        let json = #"""
        {"schemaVersion": 1, "scenes": [
          {"id": "pantalla-pip", "name": "Pantalla + PiP", "size": [1920, 1080],
           "layers": [
             {"source": {"screen": {}}, "rect": [0, 0, 1, 1], "fit": "fill"},
             {"source": {"camera": {"uniqueID": "cam-1"}}, "rect": [0.72, 0.70, 0.25, 0.25], "role": "pip", "radius": 0.02, "mirror": true}
           ],
           "transition": {"kind": "fade", "ms": 250}}
        ]}
        """#
        let decoded = try SceneDocument.decode(Data(json.utf8))
        let scene = try #require(decoded.scene("pantalla-pip"))
        #expect(scene.layers[0].source == .screen(display: nil) && scene.layers[0].fit == .fill)
        #expect(scene.layers[1].source == .camera(uniqueID: "cam-1") && scene.layers[1].role == .pip && scene.layers[1].mirror)
        #expect(scene.transition == SceneTransition(kind: .fade, ms: 250) && scene.width == 1920 && scene.height == 1080)
        // Round trip.
        #expect(try SceneDocument.decode(decoded.encoded()) == decoded)
    }

    @Test func badDocumentsSayWhy() throws {
        func problem(_ change: (inout SceneDocument) -> Void) -> SceneDocument.Problem? {
            var copy = document
            change(&copy)
            do { try copy.validate(); return nil } catch { return error as? SceneDocument.Problem }
        }
        #expect(problem { _ in } == nil)
        #expect(problem { $0.scenes = [] } == .empty)
        #expect(problem { $0.scenes[0].id = "Con Mayúsculas" } == .badID("Con Mayúsculas"))
        #expect(problem { $0.scenes[1].id = "pantalla-pip" } == .duplicateID("pantalla-pip"))
        #expect(problem { $0.scenes[0].layers[1].rect = SceneRect(0.9, 0.9, 0.25, 0.25) } == .badRect("pantalla-pip"))
        #expect(problem { $0.scenes[0].layers[1].radius = 0.8 } == .badValue("pantalla-pip"))
        #expect(problem { $0.scenes[0].size = [100, 100] } == .badSize("pantalla-pip"))
        #expect(problem { $0.scenes[0].layers.append($0.scenes[0].layers[1]) } == .twoPiPs("pantalla-pip"))
        #expect(throws: SceneDocument.Problem.unsupportedVersion(2)) {
            try SceneDocument.decode(Data(#"{"schemaVersion": 2, "scenes": []}"#.utf8))
        }
    }
}

@Suite struct SceneStateTests {
    @Test func changesGiveTheirEvent() {
        var state = SceneState(scene: "pantalla-pip")
        #expect(state.apply(.select("pantalla-pip"), in: document) == nil, "same scene: nothing to log")
        #expect(state.apply(.select("missing"), in: document) == nil)
        #expect(state.apply(.togglePiP, in: document) == .pip(visible: false, corner: .bottomRight))
        #expect(state.apply(.nextCorner, in: document) == .pip(visible: true, corner: .bottomLeft), "clockwise, and it shows again")
        #expect(state.apply(.nextCorner, in: document) == .pip(visible: true, corner: .topLeft))
        #expect(state.apply(.select("camara"), in: document) == .scene(id: "camara", transition: .cut))
        #expect(state.apply(.togglePiP, in: document) == nil, "the camera scene has no PiP")
        #expect(state.apply(.select("pantalla-pip"), in: document) == .scene(id: "pantalla-pip", transition: SceneTransition(kind: .fade, ms: 250)))
    }

    @Test func aRemovedSceneFallsBackToTheFirst() {
        #expect(SceneState(scene: "gone").resolved(in: document).scene == "pantalla-pip")
        #expect(SceneState(scene: "camara").resolved(in: document).scene == "camara")
    }
}

@Suite struct SceneLayoutTests {
    @Test func fillCropsAndFitLetterboxes() throws {
        let wide = CGSize(width: 2000, height: 1000)  // 2:1 into 16:9
        var layout = SceneLayout(scene: cameraScene, state: SceneState(scene: "camara"), sourceSizes: [.camera(uniqueID: "abc"): wide])
        let fill = try #require(layout.placements.first)
        #expect(fill.destination == CGRect(x: 0, y: 0, width: 1920, height: 1080))
        #expect(abs(fill.crop.width - (16.0 / 9) / 2) < 1e-9 && abs(fill.crop.midX - 0.5) < 1e-9 && fill.crop.height == 1)
        var fit = cameraScene
        fit.layers[0].fit = .fit
        layout = SceneLayout(scene: fit, state: SceneState(scene: "camara"), sourceSizes: [.camera(uniqueID: "abc"): wide])
        let letterbox = try #require(layout.placements.first)
        #expect(letterbox.crop == CGRect(x: 0, y: 0, width: 1, height: 1))
        #expect(letterbox.content.width == 1920 && letterbox.content.height == 960 && letterbox.content.midY == 540)
    }

    @Test func pipHidesAndMovesWithAnEvenMargin() throws {
        let hidden = SceneLayout(scene: pipScene, state: SceneState(scene: "pantalla-pip", pipVisible: false))
        #expect(hidden.placements.count == 1)
        let moved = SceneLayout(scene: pipScene, state: SceneState(scene: "pantalla-pip", pipCorner: .topLeft))
        let pip = try #require(moved.placements.last)
        // 3 % of the shorter side (1080 px) on both axes.
        #expect(abs(pip.destination.minX - 32.4) < 1e-6 && abs(pip.destination.minY - 32.4) < 1e-6)
        #expect(pip.destination.width == 480 && pip.mirror && pip.radius == 0.1)
        #expect(SceneLayout.corner(of: SceneRect(0.72, 0.70, 0.25, 0.25)) == .bottomRight)
    }
}

/// The compositor really draws: a texture read back after one pass.
@Suite struct SceneCompositorTests {
    private func pixel(_ texture: any MTLTexture, _ x: Int, _ y: Int) -> [UInt8] {
        var bytes = [UInt8](repeating: 0, count: 4)
        texture.getBytes(&bytes, bytesPerRow: texture.width * 4, from: MTLRegionMake2D(x, y, 1, 1), mipmapLevel: 0)
        return bytes  // B, G, R, A
    }

    private func target(_ device: any MTLDevice, _ width: Int, _ height: Int) -> (any MTLTexture)? {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
        descriptor.usage = [.renderTarget, .shaderRead]
        descriptor.storageMode = .shared
        return device.makeTexture(descriptor: descriptor)
    }

    @Test(.enabled(if: MTLCreateSystemDefaultDevice() != nil))
    func layersLandWhereTheLayoutSays() throws {
        let compositor = try #require(SceneCompositor())
        let texture = try #require(target(compositor.device, 192, 108))
        let scene = ScenePreset(id: "a", name: "A", layers: [
            SceneLayer(source: .background(id: "red")),
            SceneLayer(source: .background(id: "blue"), rect: SceneRect(0.5, 0.5, 0.5, 0.5)),
        ])
        let colors: [SceneSourceRef: SIMD4<Float>] = [.background(id: "red"): SIMD4(1, 0, 0, 1), .background(id: "blue"): SIMD4(0, 0, 1, 1)]
        let buffer = try #require(compositor.makeCommandBuffer())
        compositor.encode([.init(layout: SceneLayout(scene: scene, state: SceneState(scene: "a")))], into: texture,
                          commandBuffer: buffer, pictures: [:], colors: colors)
        buffer.commit(); buffer.waitUntilCompleted()
        #expect(pixel(texture, 10, 10) == [0, 0, 255, 255], "red, top-left")
        #expect(pixel(texture, 150, 80) == [255, 0, 0, 255], "blue, bottom-right quarter")
    }

    @Test(.enabled(if: MTLCreateSystemDefaultDevice() != nil))
    func aFadeMixesAndAPictureIsMirrored() throws {
        let compositor = try #require(SceneCompositor())
        let texture = try #require(target(compositor.device, 64, 36))
        // A 2×1 picture: green on the left, white on the right.
        var picture: CVPixelBuffer?
        let attributes = [kCVPixelBufferIOSurfacePropertiesKey as String: [:], kCVPixelBufferMetalCompatibilityKey as String: true] as CFDictionary
        CVPixelBufferCreate(nil, 2, 1, kCVPixelFormatType_32BGRA, attributes, &picture)
        let buffer = try #require(picture)
        CVPixelBufferLockBaseAddress(buffer, [])
        let base = try #require(CVPixelBufferGetBaseAddress(buffer)).assumingMemoryBound(to: UInt8.self)
        for (index, value) in [0, 255, 0, 255, 255, 255, 255, 255].enumerated() { base[index] = UInt8(value) }
        CVPixelBufferUnlockBaseAddress(buffer, [])
        let camera = SceneSourceRef.camera(uniqueID: nil)
        let mirrored = ScenePreset(id: "m", name: "M", layers: [SceneLayer(source: camera, mirror: true)])
        let black = ScenePreset(id: "b", name: "B", layers: [SceneLayer(source: .background(id: "black"))])
        let commands = try #require(compositor.makeCommandBuffer())
        compositor.encode([.init(layout: SceneLayout(scene: mirrored, state: SceneState(scene: "m")))], into: texture,
                          commandBuffer: commands, pictures: [camera: buffer], colors: [:])
        commands.commit(); commands.waitUntilCompleted()
        #expect(pixel(texture, 2, 18) == [255, 255, 255, 255], "mirrored: white on the left")
        #expect(pixel(texture, 61, 18) == [0, 255, 0, 255], "and green on the right")
        // Half way through a fade from black: half the picture.
        let fade = try #require(compositor.makeCommandBuffer())
        compositor.encode([.init(layout: SceneLayout(scene: black, state: SceneState(scene: "b"))),
                           .init(layout: SceneLayout(scene: mirrored, state: SceneState(scene: "m")), weight: 0.5)],
                          into: texture, commandBuffer: fade, pictures: [camera: buffer],
                          colors: [.background(id: "black"): SIMD4(0, 0, 0, 1)])
        fade.commit(); fade.waitUntilCompleted()
        let mixed = pixel(texture, 61, 18)
        #expect((126...129).contains(Int(mixed[1])) && mixed[0] == 0 && mixed[2] == 0)
    }
    @Test(.enabled(if: MTLCreateSystemDefaultDevice() != nil))
    func aCircleWithShadowIsRoundAndCastsBelow() throws {
        let compositor = try #require(SceneCompositor())
        let texture = try #require(target(compositor.device, 200, 100))
        // A white circle in the middle (the 100×100 square of a 0.5×1 rect), shadow at full strength.
        let scene = ScenePreset(id: "c", name: "C", size: [200, 100], layers: [
            SceneLayer(source: .background(id: "bg")),
            SceneLayer(source: .background(id: "dot"), rect: SceneRect(0.25, 0, 0.5, 1), mask: .circle, shadow: 1),
        ])
        let colors: [SceneSourceRef: SIMD4<Float>] = [.background(id: "bg"): SIMD4(1, 1, 1, 1), .background(id: "dot"): SIMD4(1, 0, 0, 1)]
        let buffer = try #require(compositor.makeCommandBuffer())
        compositor.encode([.init(layout: SceneLayout(scene: scene, state: SceneState(scene: "c")))], into: texture,
                          commandBuffer: buffer, pictures: [:], colors: colors)
        buffer.commit(); buffer.waitUntilCompleted()
        #expect(pixel(texture, 100, 50) == [0, 0, 255, 255], "red in the center")
        // Just outside the circle, down and to the left (dropped shadow): white, darkened, not red.
        let shaded = pixel(texture, 65, 88)
        #expect((40...245).contains(Int(shaded[1])) && shaded[0] == shaded[1], "the shadow darkens the white")
        let above = pixel(texture, 65, 12)
        #expect(above[1] > shaded[1], "the shadow falls below")
        #expect(pixel(texture, 5, 50) == [255, 255, 255, 255], "far away, no shadow")
    }
}

@Suite struct SceneMaskTests {
    @Test func aCircleIsSquareOnItsCornerAndRoundTrips() throws {
        let scene = ScenePreset(id: "p", name: "P", layers: [
            SceneLayer(source: .screen(display: nil)),
            SceneLayer(source: .camera(uniqueID: nil), rect: SceneRect(0.72, 0.70, 0.25, 0.25), role: .pip, mask: .circle, feather: 0.1, shadow: 0.5),
        ])
        let pip = try #require(SceneLayout(scene: scene, state: SceneState(scene: "p")).placements.last)
        #expect(pip.destination.width == pip.destination.height, "square")
        #expect(abs(pip.destination.maxX - (0.97 * 1920)) < 0.5 && abs(pip.destination.maxY - (0.95 * 1080)) < 0.5, "against its corner")
        #expect(pip.radius == 0.5 && pip.feather == 0.1 && pip.shadow == 0.5)
        let document = SceneDocument(scenes: [scene])
        #expect(try SceneDocument.decode(document.encoded()) == document)
        var bad = scene
        bad.layers[1].feather = 0.6
        #expect(throws: SceneDocument.Problem.badValue("p")) { try SceneDocument(scenes: [bad]).validate() }
    }

    @Test func aLayerWithoutTheNewFieldsReadsAsBefore() throws {
        let json = #"{"schemaVersion":1,"scenes":[{"id":"a","name":"A","layers":[{"source":{"camera":{}},"radius":0.1}]}]}"#
        let layer = try #require(SceneDocument.decode(Data(json.utf8)).scenes.first?.layers.first)
        #expect(layer.mask == .rect && layer.feather == 0 && layer.shadow == 0 && layer.radius == 0.1)
        #expect(!String(decoding: try JSONEncoder().encode(layer), as: UTF8.self).contains("mask"), "defaults are not written")
    }
}

@Test func aCameraGetsTheLargestPresetItSupports() {
    #expect(SceneSources.preset(supported: { $0 != .hd1920x1080 }) == .hd1280x720, "a 720p FaceTime HD")
    #expect(SceneSources.preset(supported: { _ in true }) == .hd1920x1080)
    #expect(SceneSources.preset(supported: { $0 == .high }) == .high)
}
