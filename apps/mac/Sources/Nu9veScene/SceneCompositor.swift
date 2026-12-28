import CoreGraphics
import CoreVideo
import Foundation
import Metal

/// Draws a scene's layers into a texture with Metal (design §5.1): one quad per layer with crop,
/// mirror, rounded corners and opacity, straight from the sources' IOSurface-backed pixel buffers
/// (`CVMetalTextureCache`, no copy). A fade draws the outgoing layout and then the incoming one at
/// its weight. Knows no app and no window: the caller owns the target and the timing.
public final class SceneCompositor {
    /// One layout and how much of it shows: 1 alone, or the outgoing (1) and incoming (0…1) of a fade.
    public struct Pass {
        public var layout: SceneLayout
        public var weight: Float
        public init(layout: SceneLayout, weight: Float = 1) { self.layout = layout; self.weight = weight }
    }

    public let device: any MTLDevice
    public let pixelFormat: MTLPixelFormat
    private let queue: any MTLCommandQueue
    private let pipeline: any MTLRenderPipelineState
    private var cache: CVMetalTextureCache?

    public init?(device: (any MTLDevice)? = MTLCreateSystemDefaultDevice(), pixelFormat: MTLPixelFormat = .bgra8Unorm) {
        guard let device, let queue = device.makeCommandQueue(),
              let library = try? device.makeLibrary(source: Self.shader, options: nil),
              let vertex = library.makeFunction(name: "sceneVertex"),
              let fragment = library.makeFunction(name: "sceneFragment") else { return nil }
        let descriptor = MTLRenderPipelineDescriptor()
        descriptor.vertexFunction = vertex
        descriptor.fragmentFunction = fragment
        let attachment = descriptor.colorAttachments[0]!
        attachment.pixelFormat = pixelFormat
        // Premultiplied alpha: the fragment returns rgb·a.
        attachment.isBlendingEnabled = true
        attachment.rgbBlendOperation = .add
        attachment.alphaBlendOperation = .add
        attachment.sourceRGBBlendFactor = .one
        attachment.sourceAlphaBlendFactor = .one
        attachment.destinationRGBBlendFactor = .oneMinusSourceAlpha
        attachment.destinationAlphaBlendFactor = .oneMinusSourceAlpha
        guard let pipeline = try? device.makeRenderPipelineState(descriptor: descriptor) else { return nil }
        self.device = device
        self.pixelFormat = pixelFormat
        self.queue = queue
        self.pipeline = pipeline
        CVMetalTextureCacheCreate(nil, nil, device, nil, &cache)
    }

    public func makeCommandBuffer() -> (any MTLCommandBuffer)? { queue.makeCommandBuffer() }

    /// Draws `passes` into `target`, cleared to `clear`. `pictures` are BGRA pixel buffers by source;
    /// `colors` fill the sources without a picture (backgrounds, or a camera that has not started),
    /// premultiplied-free RGBA in 0…1. A source with neither is skipped.
    public func encode(_ passes: [Pass], into target: any MTLTexture, commandBuffer: any MTLCommandBuffer,
                       pictures: [SceneSourceRef: CVPixelBuffer], colors: [SceneSourceRef: SIMD4<Float>],
                       clear: SIMD4<Float> = SIMD4(0, 0, 0, 1)) {
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        pass.colorAttachments[0].clearColor = MTLClearColor(red: Double(clear.x), green: Double(clear.y), blue: Double(clear.z), alpha: Double(clear.w))
        guard let encoder = commandBuffer.makeRenderCommandEncoder(descriptor: pass) else { return }
        encoder.setRenderPipelineState(pipeline)
        var held: [CVMetalTexture] = []
        let targetSize = SIMD2<Float>(Float(target.width), Float(target.height))
        for pass in passes where pass.weight > 0 {
            let scale = SIMD2<Float>(targetSize.x / Float(max(1, pass.layout.size.width)),
                                     targetSize.y / Float(max(1, pass.layout.size.height)))
            for placement in pass.layout.placements {
                var quad = QuadUniforms()
                let rect = placement.content
                quad.dest = SIMD4(Float(rect.minX) * scale.x, Float(rect.minY) * scale.y,
                                  Float(rect.width) * scale.x, Float(rect.height) * scale.y)
                let shorter = min(quad.dest.z, quad.dest.w)
                quad.feather = Float(placement.feather) * shorter
                if placement.shadow > 0, pictures[placement.source] != nil || colors[placement.source] != nil {
                    // The shadow first, under the layer: the same outline, larger, lower and blurred.
                    var shade = QuadUniforms()
                    let blur = shorter * 0.12 * Float(placement.shadow) + 2
                    let drop = blur * 0.4
                    shade.dest = SIMD4(quad.dest.x - blur, quad.dest.y - blur + drop, quad.dest.z + 2 * blur, quad.dest.w + 2 * blur)
                    shade.target = targetSize
                    shade.radius = Float(placement.radius)
                    shade.opacity = 0.65 * Float(placement.shadow) * Float(placement.opacity) * pass.weight
                    shade.color = SIMD4(0, 0, 0, 1)
                    shade.useTexture = 2
                    shade.blur = blur
                    encoder.setVertexBytes(&shade, length: MemoryLayout<QuadUniforms>.stride, index: 0)
                    encoder.setFragmentBytes(&shade, length: MemoryLayout<QuadUniforms>.stride, index: 0)
                    encoder.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4)
                }
                quad.crop = SIMD4(Float(placement.crop.minX), Float(placement.crop.minY),
                                  Float(placement.crop.width), Float(placement.crop.height))
                quad.target = targetSize
                quad.radius = Float(placement.radius)
                quad.opacity = Float(placement.opacity) * pass.weight
                quad.mirror = placement.mirror ? 1 : 0
                if let buffer = pictures[placement.source], let texture = texture(buffer) {
                    held.append(texture.cv)
                    quad.useTexture = 1
                    encoder.setFragmentTexture(texture.metal, index: 0)
                } else if let color = colors[placement.source] {
                    quad.useTexture = 0
                    quad.color = color
                } else {
                    continue
                }
                encoder.setVertexBytes(&quad, length: MemoryLayout<QuadUniforms>.stride, index: 0)
                encoder.setFragmentBytes(&quad, length: MemoryLayout<QuadUniforms>.stride, index: 0)
                encoder.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4)
            }
        }
        encoder.endEncoding()
        // The CVMetalTextures must live until the GPU is done with them.
        let keep = Held(textures: held)
        commandBuffer.addCompletedHandler { _ in _ = keep }
    }

    private func texture(_ buffer: CVPixelBuffer) -> (cv: CVMetalTexture, metal: any MTLTexture)? {
        guard let cache, CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA else { return nil }
        var texture: CVMetalTexture?
        let status = CVMetalTextureCacheCreateTextureFromImage(nil, cache, buffer, nil, .bgra8Unorm,
                                                               CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer), 0, &texture)
        guard status == kCVReturnSuccess, let texture, let metal = CVMetalTextureGetTexture(texture) else { return nil }
        return (texture, metal)
    }

    /// Frees textures of buffers no longer drawn; call when the sources stop.
    public func flush() { if let cache { CVMetalTextureCacheFlush(cache, 0) } }

    private final class Held: @unchecked Sendable {
        let textures: [CVMetalTexture]
        init(textures: [CVMetalTexture]) { self.textures = textures }
    }

    // Must match `Quad` in the shader, field by field.
    struct QuadUniforms {
        var dest = SIMD4<Float>.zero
        var crop = SIMD4<Float>(0, 0, 1, 1)
        var color = SIMD4<Float>(0, 0, 0, 1)
        var target = SIMD2<Float>(1, 1)
        var radius: Float = 0
        var opacity: Float = 1
        var mirror: Float = 0
        /// 0 color, 1 picture, 2 shadow.
        var useTexture: Float = 0
        /// Soft edge in target pixels.
        var feather: Float = 0
        /// Shadow blur in target pixels (only for `useTexture == 2`).
        var blur: Float = 0
    }

    static let shader = """
    #include <metal_stdlib>
    using namespace metal;

    struct Quad {
        float4 dest;      // x, y, width, height in target pixels, top-left origin
        float4 crop;      // x, y, width, height in 0..1 of the source
        float4 color;
        float2 target;
        float radius;     // fraction of the shorter side
        float opacity;
        float mirror;
        float useTexture; // 0 color, 1 picture, 2 shadow
        float feather;    // soft edge in pixels
        float blur;       // shadow blur in pixels
    };

    // Signed distance to a rounded rectangle centered at 0: negative inside.
    static float roundedBox(float2 p, float2 half_size, float r) {
        float2 d = abs(p) - (half_size - r);
        return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r;
    }

    struct VOut {
        float4 position [[position]];
        float2 uv;
        float2 local;
    };

    vertex VOut sceneVertex(uint vid [[vertex_id]], constant Quad& q [[buffer(0)]]) {
        float2 corner = float2(float(vid & 1), float(vid >> 1));
        float2 p = q.dest.xy + corner * q.dest.zw;
        VOut out;
        out.position = float4(p.x / q.target.x * 2.0 - 1.0, 1.0 - p.y / q.target.y * 2.0, 0.0, 1.0);
        float u = q.mirror > 0.5 ? 1.0 - corner.x : corner.x;
        out.uv = q.crop.xy + float2(u, corner.y) * q.crop.zw;
        out.local = corner * q.dest.zw;
        return out;
    }

    fragment float4 sceneFragment(VOut in [[stage_in]], constant Quad& q [[buffer(0)]],
                                  texture2d<float> picture [[texture(0)]]) {
        constexpr sampler linear(filter::linear, address::clamp_to_edge);
        float2 half_size = q.dest.zw * 0.5;
        if (q.useTexture > 1.5) {
            // The layer's outline inside this larger quad, blurred by `blur`.
            float2 inner = max(half_size - q.blur, float2(1.0));
            float r = q.radius * 2.0 * min(inner.x, inner.y);
            float distance = roundedBox(in.local - half_size, inner, r);
            float a = 1.0 - smoothstep(-q.blur, q.blur, distance);
            a *= q.opacity;
            return float4(q.color.rgb * a, a);
        }
        float4 color = q.useTexture > 0.5 ? picture.sample(linear, in.uv) : q.color;
        float r = q.radius * min(q.dest.z, q.dest.w);
        if (r > 0.0 || q.feather > 0.0) {
            float distance = roundedBox(in.local - half_size, half_size, r);
            // A sharp edge is antialiased over one pixel; a soft one fades over `feather` inside.
            color.a *= q.feather > 0.0 ? smoothstep(0.0, 1.0, clamp(-distance / q.feather, 0.0, 1.0))
                                       : clamp(0.5 - distance, 0.0, 1.0);
        }
        color.a *= q.opacity;
        return float4(color.rgb * color.a, color.a);
    }
    """
}
