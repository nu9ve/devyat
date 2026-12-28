//! The last picture of a source, in a texture of its own: what arrives replaces what there was, so pictures never
//! pile up and the buffers of whoever makes them go back at once.

use crate::lock;
use crate::win::given;
use stalker_capture::d3d::Device;
use stalker_capture::geometry::PixelRect;
use stalker_scene::Size;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::{E_INVALIDARG, RECT};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX,
    D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    ID3D11DeviceContext1, ID3D11RenderTargetView, ID3D11ShaderResourceView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8X8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::core::{Error, Interface, Result};

/// What fills a source without a picture yet, and the patch over the scene window.
pub(crate) const DARK: [f32; 4] = [0.12, 0.12, 0.12, 1.0];

/// Rows of BGRA from the top, `stride` bytes each.
pub(crate) struct Rows<'a> {
    pub bytes: &'a [u8],
    pub stride: u32,
    pub width: u32,
    pub height: u32,
}

/// Where a picture that is already in the graphics card is.
pub(crate) struct Shared<'a> {
    pub texture: &'a ID3D11Texture2D,
    pub subresource: u32,
    pub width: u32,
    pub height: u32,
}

/// Shared by the thread that receives the pictures and the one that draws.
pub(crate) struct Latest {
    device: Device,
    held: Mutex<Option<Held>>,
    revision: AtomicU64,
}

struct Held {
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    target: ID3D11RenderTargetView,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    /// Its reduced copies are of an older picture.
    is_stale: bool,
}

impl Latest {
    pub fn new(device: &Device) -> Self {
        Self {
            device: device.clone(),
            held: Mutex::default(),
            revision: AtomicU64::new(0),
        }
    }

    /// Goes up with each picture.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Copies a picture inside the graphics card, and leaves `dark` without it.
    pub fn take(&self, picture: &Shared, dark: &[PixelRect]) -> Result<()> {
        let mut description = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: a live texture and an output that outlives the call.
        unsafe { picture.texture.GetDesc(&mut description) };
        let width = picture.width.min(description.Width);
        let height = picture.height.min(description.Height);
        let mut held = lock(&self.held);
        let held = self.fitting(&mut held, width, height, description.Format)?;
        let part = D3D11_BOX {
            left: 0,
            top: 0,
            front: 0,
            right: width,
            bottom: height,
            back: 1,
        };
        // SAFETY: both textures are of this device and of one format, and the box is inside both.
        unsafe {
            self.device.context().CopySubresourceRegion(
                &held.texture,
                0,
                0,
                0,
                0,
                picture.texture,
                picture.subresource,
                Some(&part),
            );
        }
        self.darken(held, dark);
        self.changed(held);
        Ok(())
    }

    /// Uploads a picture that is in memory.
    pub fn upload(&self, rows: &Rows) -> Result<()> {
        // The last row may end with its last pixel.
        let row = rows.width as usize * 4;
        let needed = rows.stride as usize * (rows.height as usize).saturating_sub(1) + row;
        if rows.bytes.len() < needed || (rows.stride as usize) < row {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let mut held = lock(&self.held);
        let held = self.fitting(
            &mut held,
            rows.width,
            rows.height,
            DXGI_FORMAT_B8G8R8A8_UNORM,
        )?;
        // SAFETY: the bytes have `height` rows `stride` apart, checked above, and the texture is of that size.
        unsafe {
            self.device.context().UpdateSubresource(
                &held.texture,
                0,
                None,
                rows.bytes.as_ptr().cast(),
                rows.stride,
                0,
            );
        }
        self.changed(held);
        Ok(())
    }

    pub fn size(&self) -> Option<Size> {
        lock(&self.held)
            .as_ref()
            .map(|held| Size::new(f64::from(held.width), f64::from(held.height)))
    }

    /// The picture to draw with, its reduced copies up to date: without them a small camera would shimmer.
    pub fn view(&self) -> Option<ID3D11ShaderResourceView> {
        let mut held = lock(&self.held);
        let held = held.as_mut()?;
        if std::mem::take(&mut held.is_stale) {
            // SAFETY: the texture of this view was made to generate them.
            unsafe { self.device.context().GenerateMips(&held.view) };
        }
        Some(held.view.clone())
    }

    fn changed(&self, held: &mut Held) {
        held.is_stale = true;
        self.revision.fetch_add(1, Ordering::Release);
    }

    fn darken(&self, held: &Held, dark: &[PixelRect]) {
        let whole = PixelRect::new(0, 0, held.width as i32, held.height as i32);
        let rects: Vec<RECT> = dark
            .iter()
            .filter_map(|rect| rect.intersection(&whole))
            .map(RECT::from)
            .collect();
        if rects.is_empty() {
            return;
        }
        if let Ok(context) = self.device.context().cast::<ID3D11DeviceContext1>() {
            // SAFETY: a view of a texture of this device, and rectangles inside it.
            unsafe { context.ClearView(&held.target, &DARK, Some(&rects)) };
        }
    }

    /// The texture there is, or a new one when the picture changed its size.
    fn fitting<'a>(
        &self,
        held: &'a mut Option<Held>,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
    ) -> Result<&'a mut Held> {
        let fits = held
            .as_ref()
            .is_some_and(|held| (held.width, held.height, held.format) == (width, height, format));
        if !fits {
            *held = Some(Held::new(&self.device, width, height, format)?);
        }
        given(held.as_mut())
    }
}

impl Held {
    fn new(device: &Device, width: u32, height: u32, format: DXGI_FORMAT) -> Result<Self> {
        let is_known = [DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8X8_UNORM].contains(&format);
        if !is_known || width == 0 || height == 0 {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let description = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            // All of them, down to one pixel.
            MipLevels: 0,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        };
        let (mut texture, mut view, mut target) = (None, None, None);
        // SAFETY: the description and the outputs outlive the calls, and the views are of the new texture.
        unsafe {
            let raw = device.raw();
            raw.CreateTexture2D(&description, None, Some(&mut texture))?;
            let texture = given(texture)?;
            raw.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            raw.CreateRenderTargetView(&texture, None, Some(&mut target))?;
            Ok(Self {
                texture,
                view: given(view)?,
                target: given(target)?,
                width,
                height,
                format,
                is_stale: false,
            })
        }
    }
}
