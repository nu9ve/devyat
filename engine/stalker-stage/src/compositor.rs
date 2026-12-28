//! Puts the layers of a scene together, with the numbers of `SceneCompositor.swift`.

use crate::Result;
use crate::win::{given, or};
use stalker_capture::d3d::Device;
use stalker_scene::{Placement, SceneLayout, SceneSourceRef, Size};
use std::collections::HashMap;
use windows::Win32::Graphics::Direct3D::Fxc::{
    D3DCOMPILE_ENABLE_STRICTNESS, D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile,
};
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BLEND_DESC,
    D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC,
    D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER, D3D11_CULL_NONE, D3D11_FILL_SOLID,
    D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_FLOAT32_MAX, D3D11_RASTERIZER_DESC,
    D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11BlendState, ID3D11Buffer,
    ID3D11PixelShader, ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState,
    ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::{PCSTR, Result as WindowsResult, s};

const SHADER: &str = include_str!("scene.hlsl");
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// What a source has to show now.
#[derive(Clone, Debug)]
pub(crate) enum Fill {
    Picture {
        view: ID3D11ShaderResourceView,
        size: Size,
    },
    Color([f32; 4]),
}

pub(crate) type Fills = HashMap<SceneSourceRef, Fill>;

/// One scene over what there is already. A transition is two.
#[derive(Clone, Debug)]
pub(crate) struct Pass {
    pub layout: SceneLayout,
    pub weight: f64,
}

/// The constants of the shader, in its order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Quad {
    destination: [f32; 4],
    crop: [f32; 4],
    color: [f32; 4],
    target: [f32; 2],
    radius: f32,
    opacity: f32,
    mirror: f32,
    mode: f32,
    feather: f32,
    blur: f32,
}

const COLOR: f32 = 0.0;
const PICTURE: f32 = 1.0;
const SHADOW: f32 = 2.0;

pub(crate) struct Compositor {
    device: Device,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    constants: ID3D11Buffer,
    blend: ID3D11BlendState,
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
}

impl Compositor {
    pub fn new(device: &Device) -> Result<Self> {
        Self::make(device).map_err(or("No se pudo preparar la escena en la tarjeta gráfica"))
    }

    fn make(device: &Device) -> WindowsResult<Self> {
        let raw = device.raw();
        let vertex_code = compile(s!("vertex_main"), s!("vs_4_0"))?;
        let pixel_code = compile(s!("pixel_main"), s!("ps_4_0"))?;
        let buffer = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<Quad>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut targets = [D3D11_RENDER_TARGET_BLEND_DESC::default(); 8];
        targets[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let over = D3D11_BLEND_DESC {
            RenderTarget: targets,
            ..Default::default()
        };
        let sampling = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: D3D11_FLOAT32_MAX,
            ..Default::default()
        };
        let faces = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let (mut vertex, mut pixel, mut constants) = (None, None, None);
        let (mut blend, mut sampler, mut raster) = (None, None, None);
        // SAFETY: the descriptions, the compiled code and the outputs outlive the calls.
        unsafe {
            raw.CreateVertexShader(bytes(&vertex_code), None, Some(&mut vertex))?;
            raw.CreatePixelShader(bytes(&pixel_code), None, Some(&mut pixel))?;
            raw.CreateBuffer(&buffer, None, Some(&mut constants))?;
            raw.CreateBlendState(&over, Some(&mut blend))?;
            raw.CreateSamplerState(&sampling, Some(&mut sampler))?;
            raw.CreateRasterizerState(&faces, Some(&mut raster))?;
        }
        Ok(Self {
            device: device.clone(),
            vertex: given(vertex)?,
            pixel: given(pixel)?,
            constants: given(constants)?,
            blend: given(blend)?,
            sampler: given(sampler)?,
            raster: given(raster)?,
        })
    }

    /// Paints `target` black and the scenes in the part of it that `area` says: x, y, width and height, in pixels.
    pub fn draw(
        &self,
        target: &ID3D11RenderTargetView,
        area: [f32; 4],
        passes: &[Pass],
        fills: &Fills,
    ) {
        let context = self.device.context();
        let viewport = D3D11_VIEWPORT {
            TopLeftX: area[0],
            TopLeftY: area[1],
            Width: area[2],
            Height: area[3],
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        // SAFETY: every object is of this device and lives through the calls. Only this thread sets the state of
        // the context; the others just copy, which does not change it.
        unsafe {
            context.ClearRenderTargetView(target, &BLACK);
            context.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            context.OMSetBlendState(&self.blend, None, u32::MAX);
            context.RSSetState(&self.raster);
            context.RSSetViewports(Some(&[viewport]));
            context.IASetInputLayout(None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(&self.pixel, None);
            let constants = [Some(self.constants.clone())];
            context.VSSetConstantBuffers(0, Some(&constants));
            context.PSSetConstantBuffers(0, Some(&constants));
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        }
        for pass in passes {
            for placement in &pass.layout.placements {
                let Some(fill) = fills.get(&placement.source) else {
                    continue;
                };
                let view = match fill {
                    Fill::Picture { view, .. } => Some(view.clone()),
                    Fill::Color(_) => None,
                };
                for quad in quads(placement, pass, [area[2], area[3]], fill) {
                    // SAFETY: as above; the buffer has the size of `Quad`, which lives through the call.
                    unsafe {
                        context.UpdateSubresource(
                            &self.constants,
                            0,
                            None,
                            (&raw const quad).cast(),
                            0,
                            0,
                        );
                        context.PSSetShaderResources(0, Some(std::slice::from_ref(&view)));
                        context.Draw(4, 0);
                    }
                }
            }
        }
        // SAFETY: unbinding takes nothing. The pictures and the target may be replaced before the next time.
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(None, None);
        }
    }
}

/// The shadow of a layer, if it has one, and the layer.
fn quads(
    placement: &Placement,
    pass: &Pass,
    target: [f32; 2],
    fill: &Fill,
) -> impl Iterator<Item = Quad> {
    let size = pass.layout.size;
    let scale_x = f64::from(target[0]) / size.width;
    let scale_y = f64::from(target[1]) / size.height;
    let content = placement.content;
    let x = (content.x * scale_x) as f32;
    let y = (content.y * scale_y) as f32;
    let width = (content.width * scale_x) as f32;
    let height = (content.height * scale_y) as f32;
    let shorter = width.min(height);
    let weight = pass.weight.clamp(0.0, 1.0);
    let opacity = (placement.opacity * weight) as f32;
    let radius = placement.radius as f32;
    let layer = Quad {
        destination: [x, y, width, height],
        crop: [
            placement.crop.x as f32,
            placement.crop.y as f32,
            placement.crop.width as f32,
            placement.crop.height as f32,
        ],
        color: match fill {
            Fill::Color(color) => *color,
            Fill::Picture { .. } => [0.0; 4],
        },
        target,
        radius,
        opacity,
        mirror: if placement.mirror { 1.0 } else { 0.0 },
        mode: match fill {
            Fill::Color(_) => COLOR,
            Fill::Picture { .. } => PICTURE,
        },
        feather: placement.feather as f32 * shorter,
        blur: 0.0,
    };
    let depth = placement.shadow as f32;
    let shadow = (depth > 0.0).then(|| {
        let blur = shorter * 0.12 * depth + 2.0;
        let drop = blur * 0.4;
        Quad {
            destination: [
                x - blur,
                y - blur + drop,
                width + blur * 2.0,
                height + blur * 2.0,
            ],
            crop: [0.0, 0.0, 1.0, 1.0],
            color: BLACK,
            target,
            radius,
            opacity: 0.65 * depth * opacity,
            mode: SHADOW,
            blur,
            ..Quad::default()
        }
    });
    let is_seen = opacity > 0.0 && width > 0.0 && height > 0.0;
    shadow.into_iter().chain([layer]).filter(move |_| is_seen)
}

fn compile(entry: PCSTR, target: PCSTR) -> WindowsResult<ID3DBlob> {
    let (mut code, mut complaints) = (None, None);
    // SAFETY: the source has the length it says, the names are constants and the outputs outlive the call.
    let compiled = unsafe {
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            s!("scene.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_ENABLE_STRICTNESS,
            0,
            &mut code,
            Some(&mut complaints),
        )
    };
    if let Err(error) = compiled {
        let text = complaints
            .as_ref()
            .map(|text| String::from_utf8_lossy(bytes(text)).into_owned())
            .unwrap_or_default();
        return Err(windows::core::Error::new(error.code(), text));
    }
    given(code)
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: the blob owns that many bytes and never changes them, and the slice does not outlive it.
    unsafe {
        let start = blob.GetBufferPointer().cast::<u8>().cast_const();
        std::slice::from_raw_parts(start, blob.GetBufferSize())
    }
}

/// A texture to draw a preview in.
pub(crate) struct Sheet {
    pub texture: ID3D11Texture2D,
    pub view: ID3D11RenderTargetView,
    pub size: (u32, u32),
}

impl Sheet {
    pub fn new(device: &Device, size: (u32, u32)) -> WindowsResult<Self> {
        let description = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let (mut texture, mut view) = (None, None);
        // SAFETY: the description and the outputs outlive the calls, and the view is of the new texture.
        unsafe {
            device
                .raw()
                .CreateTexture2D(&description, None, Some(&mut texture))?;
            let texture = given(texture)?;
            device
                .raw()
                .CreateRenderTargetView(&texture, None, Some(&mut view))?;
            Ok(Self {
                texture,
                view: given(view)?,
                size,
            })
        }
    }
}

/// Ports the tests of `SceneTests.swift`. Those that draw need a graphics card, and pass without one.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Pixels;
    use crate::texture::{Latest, Rows};
    use stalker_scene::{Mask, SceneLayer, ScenePreset, SceneRect, SceneState};

    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

    fn background(id: &str) -> SceneSourceRef {
        SceneSourceRef::Background { id: id.to_owned() }
    }

    fn layer(id: &str) -> SceneLayer {
        SceneLayer::new(background(id))
    }

    fn pass(size: [i64; 2], layers: Vec<SceneLayer>, weight: f64, fills: &Fills) -> Pass {
        let mut scene = ScenePreset::new("prueba", "Prueba", layers);
        scene.size = size.to_vec();
        let sizes = fills
            .iter()
            .filter_map(|(source, fill)| match fill {
                Fill::Picture { size, .. } => Some((source.clone(), *size)),
                Fill::Color(_) => None,
            })
            .collect();
        Pass {
            layout: SceneLayout::new(&scene, &SceneState::new("prueba"), &sizes),
            weight,
        }
    }

    struct Bench {
        device: Device,
        compositor: Compositor,
    }

    impl Bench {
        fn new() -> Option<Self> {
            let device = Device::new().ok()?;
            let compositor = Compositor::new(&device).unwrap();
            Some(Self { device, compositor })
        }

        fn draw(&self, size: (u32, u32), passes: &[Pass], fills: &Fills) -> Pixels {
            let sheet = Sheet::new(&self.device, size).unwrap();
            let area = [0.0, 0.0, size.0 as f32, size.1 as f32];
            self.compositor.draw(&sheet.view, area, passes, fills);
            Pixels::read(&self.device, &sheet.texture).unwrap()
        }
    }

    fn pixel(pixels: &Pixels, x: usize, y: usize) -> [u8; 4] {
        let start = y * pixels.stride as usize + x * 4;
        pixels.bytes[start..start + 4].try_into().unwrap()
    }

    #[test]
    fn the_constants_have_the_size_of_the_shader() {
        assert_eq!(size_of::<Quad>(), 80);
    }

    #[test]
    fn a_layer_lands_where_its_scene_says() {
        let fills = Fills::from([(background("a"), Fill::Color(BLUE))]);
        let mut a = layer("a");
        a.rect = SceneRect::new(0.5, 0.5, 0.25, 0.5);
        a.shadow = 1.0;
        a.feather = 0.1;
        a.opacity = 0.5;
        let pass = pass([200, 100], vec![a], 0.5, &fills);
        let drawn: Vec<Quad> = quads(
            &pass.layout.placements[0],
            &pass,
            [400.0, 200.0],
            &fills[&background("a")],
        )
        .collect();
        let [shadow, layer] = drawn[..] else {
            panic!("{drawn:?}");
        };
        assert_eq!(layer.destination, [200.0, 100.0, 100.0, 100.0]);
        assert_eq!((layer.opacity, layer.feather), (0.25, 10.0));
        assert_eq!((layer.mode, layer.color), (COLOR, BLUE));
        // 0.12 of the shorter side, and 2 more; it falls 0.4 of that.
        assert_eq!(shadow.blur, 14.0);
        assert!((shadow.destination[0] - 186.0).abs() < 0.001);
        assert!((shadow.destination[1] - 91.6).abs() < 0.001);
        assert!((shadow.destination[2] - 128.0).abs() < 0.001);
        assert!((shadow.opacity - 0.1625).abs() < 0.000_1);
    }

    #[test]
    fn nothing_is_drawn_of_what_is_not_seen() {
        let fills = Fills::from([(background("a"), Fill::Color(BLUE))]);
        let hidden = pass([200, 100], vec![layer("a")], 0.0, &fills);
        let placement = &hidden.layout.placements[0];
        let drawn = quads(placement, &hidden, [200.0, 100.0], &fills[&background("a")]);
        assert_eq!(drawn.count(), 0);
    }

    #[test]
    fn layers_go_back_to_front() {
        let Some(bench) = Bench::new() else { return };
        let fills = Fills::from([
            (background("a"), Fill::Color(RED)),
            (background("b"), Fill::Color(BLUE)),
        ]);
        let mut quarter = layer("b");
        quarter.rect = SceneRect::new(0.5, 0.5, 0.5, 0.5);
        let pass = pass([1_920, 1_080], vec![layer("a"), quarter], 1.0, &fills);
        let drawn = bench.draw((192, 108), &[pass], &fills);
        assert_eq!(pixel(&drawn, 10, 10), [0, 0, 255, 255]);
        assert_eq!(pixel(&drawn, 150, 80), [255, 0, 0, 255]);
    }

    #[test]
    fn a_mirrored_picture_swaps_its_sides() {
        let Some(bench) = Bench::new() else { return };
        let latest = Latest::new(&bench.device);
        // Green on the left, white on the right; the empty alpha must not count.
        latest
            .upload(&Rows {
                bytes: &[0, 255, 0, 0, 255, 255, 255, 0],
                stride: 8,
                width: 2,
                height: 1,
            })
            .unwrap();
        let camera = SceneSourceRef::Camera { unique_id: None };
        let fills = Fills::from([(
            camera.clone(),
            Fill::Picture {
                view: latest.view().unwrap(),
                size: latest.size().unwrap(),
            },
        )]);
        let mut mirrored = SceneLayer::new(camera);
        mirrored.mirror = true;
        let pass = pass([1_920, 1_080], vec![mirrored], 1.0, &fills);
        let drawn = bench.draw((64, 36), &[pass], &fills);
        assert_eq!(pixel(&drawn, 2, 18), [255, 255, 255, 255]);
        assert_eq!(pixel(&drawn, 61, 18), [0, 255, 0, 255]);
    }

    #[test]
    fn a_fade_goes_over_the_scene_that_leaves() {
        let Some(bench) = Bench::new() else { return };
        let fills = Fills::from([
            (background("a"), Fill::Color(BLACK)),
            (background("b"), Fill::Color([0.0, 1.0, 0.0, 1.0])),
        ]);
        let passes = [
            pass([1_920, 1_080], vec![layer("a")], 1.0, &fills),
            pass([1_920, 1_080], vec![layer("b")], 0.5, &fills),
        ];
        let [blue, green, red, _] = pixel(&bench.draw((64, 36), &passes, &fills), 32, 18);
        assert!((126..=129).contains(&green), "{green}");
        assert_eq!((blue, red), (0, 0));
    }

    #[test]
    fn a_circle_drops_its_shadow_below() {
        let Some(bench) = Bench::new() else { return };
        let fills = Fills::from([
            (background("a"), Fill::Color(WHITE)),
            (background("b"), Fill::Color(RED)),
        ]);
        let mut dot = layer("b");
        dot.rect = SceneRect::new(0.25, 0.0, 0.5, 1.0);
        dot.mask = Mask::Circle;
        dot.shadow = 1.0;
        let pass = pass([200, 100], vec![layer("a"), dot], 1.0, &fills);
        let drawn = bench.draw((200, 100), &[pass], &fills);
        assert_eq!(pixel(&drawn, 100, 50), [0, 0, 255, 255]);
        let below = pixel(&drawn, 65, 88);
        let above = pixel(&drawn, 65, 12);
        assert!((40..=245).contains(&below[1]), "{below:?}");
        assert_eq!(below[0], below[1]);
        assert!(above[1] > below[1], "{above:?} {below:?}");
        assert_eq!(pixel(&drawn, 5, 50), [255, 255, 255, 255]);
    }

    #[test]
    fn a_patch_hides_part_of_a_picture() {
        let Some(bench) = Bench::new() else { return };
        let whole = Sheet::new(&bench.device, (8, 8)).unwrap();
        let fills = Fills::from([(background("a"), Fill::Color(WHITE))]);
        let white = pass([1_920, 1_080], vec![layer("a")], 1.0, &fills);
        bench
            .compositor
            .draw(&whole.view, [0.0, 0.0, 8.0, 8.0], &[white], &fills);
        let latest = Latest::new(&bench.device);
        let picture = crate::texture::Shared {
            texture: &whole.texture,
            subresource: 0,
            width: 8,
            height: 8,
        };
        let patch = stalker_capture::geometry::PixelRect::new(4, 0, 100, 100);
        latest.take(&picture, &[patch]).unwrap();
        assert_eq!(latest.revision(), 1);
        let camera = SceneSourceRef::Screen { display: None };
        let fills = Fills::from([(
            camera.clone(),
            Fill::Picture {
                view: latest.view().unwrap(),
                size: latest.size().unwrap(),
            },
        )]);
        let shown = pass([1_920, 1_920], vec![SceneLayer::new(camera)], 1.0, &fills);
        let drawn = bench.draw((8, 8), &[shown], &fills);
        assert_eq!(pixel(&drawn, 1, 4), [255, 255, 255, 255]);
        let [blue, ..] = pixel(&drawn, 6, 4);
        assert!((30..=32).contains(&blue), "{blue}");
    }
}
