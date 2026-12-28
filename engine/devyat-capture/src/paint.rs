//! Draws the circles of the clicks over a captured picture, with Direct2D and in the graphics card.

use crate::clicks::{ClickView, Mark};
use crate::convert::describe;
use crate::d3d::Device;
use crate::screen::CapturedFrame;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_MULTI_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::core::{Error, Interface, Result};

/// The circle, in points: dark, with a thin light edge so it is also seen over dark windows.
const RADIUS: f32 = 15.0;
const STROKE: f32 = 3.0;
const EDGE: f32 = 1.0;
const DARK: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.8,
};
const LIGHT: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.6,
};

/// Keeps a copy of the last picture, since a still screen does not deliver it again while a circle fades.
pub(crate) struct Painter {
    device: Device,
    clicks: ClickView,
    factory: ID2D1Factory,
    lock: ID3D11Multithread,
    canvas: Option<Canvas>,
    /// Size of the last picture inside its texture.
    content: (i32, i32),
}

/// Two textures of the size of the captured one.
struct Canvas {
    size: (u32, u32),
    /// The picture as it was captured.
    clean: ID3D11Texture2D,
    painted: ID3D11Texture2D,
    target: ID2D1RenderTarget,
    dark: ID2D1SolidColorBrush,
    light: ID2D1SolidColorBrush,
}

impl Painter {
    pub fn new(device: &Device, clicks: ClickView) -> Result<Self> {
        // SAFETY: a constant and no options.
        let factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None) }?;
        Ok(Self {
            lock: device.raw().cast()?,
            device: device.clone(),
            clicks,
            factory,
            canvas: None,
            content: (0, 0),
        })
    }

    pub fn clicks(&self) -> &ClickView {
        &self.clicks
    }

    /// The frame with the circles of its time, or `None` when it has none.
    pub fn paint(&mut self, frame: &CapturedFrame) -> Result<Option<CapturedFrame>> {
        let captured = describe(frame.texture());
        let size = (captured.Width, captured.Height);
        let canvas = match self.canvas.take() {
            Some(canvas) if canvas.size == size => canvas,
            _ => self.canvas(&captured)?,
        };
        // SAFETY: two textures of this device with the same size and format.
        unsafe {
            self.device
                .context()
                .CopyResource(&canvas.clean, frame.texture());
        }
        self.canvas = Some(canvas);
        self.content = (frame.width(), frame.height());
        self.draw(frame.ticks())
    }

    /// The last frame, with the circles of another time or without any.
    pub fn repaint(&mut self, ticks: i64) -> Result<Option<CapturedFrame>> {
        if let Some(painted) = self.draw(ticks)? {
            return Ok(Some(painted));
        }
        Ok(self
            .canvas
            .as_ref()
            .map(|canvas| CapturedFrame::from_part(canvas.clean.clone(), ticks, self.content)))
    }

    fn draw(&self, ticks: i64) -> Result<Option<CapturedFrame>> {
        let marks = self.clicks.at(ticks);
        let Some(canvas) = self.canvas.as_ref().filter(|_| !marks.is_empty()) else {
            return Ok(None);
        };
        // SAFETY: a live device, and each `Enter` has its `Leave`. Direct2D changes the state of the context that
        // the other threads share, so none of them gets in between.
        let drawn = unsafe {
            self.lock.Enter();
            self.device
                .context()
                .CopyResource(&canvas.painted, &canvas.clean);
            let drawn = canvas.draw(&marks, self.clicks.scale());
            self.lock.Leave();
            drawn
        };
        drawn?;
        let texture = canvas.painted.clone();
        Ok(Some(CapturedFrame::from_part(texture, ticks, self.content)))
    }

    fn canvas(&self, captured: &D3D11_TEXTURE2D_DESC) -> Result<Canvas> {
        let clean = self.texture(captured)?;
        let painted = self.texture(captured)?;
        let surface: IDXGISurface = painted.cast()?;
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: captured.Format,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            // One unit is one pixel.
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        // SAFETY: a surface of a device made for BGRA; the properties and the colors outlive the calls.
        unsafe {
            let target = self
                .factory
                .CreateDxgiSurfaceRenderTarget(&surface, &properties)?;
            Ok(Canvas {
                size: (captured.Width, captured.Height),
                clean,
                painted,
                dark: target.CreateSolidColorBrush(&DARK, None)?,
                light: target.CreateSolidColorBrush(&LIGHT, None)?,
                target,
            })
        }
    }

    fn texture(&self, captured: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
        let description = D3D11_TEXTURE2D_DESC {
            MipLevels: 1,
            ArraySize: 1,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
            ..*captured
        };
        let mut texture = None;
        // SAFETY: the description and the output outlive the call.
        unsafe {
            self.device
                .raw()
                .CreateTexture2D(&description, None, Some(&mut texture))
        }?;
        texture.ok_or_else(Error::empty)
    }
}

impl Canvas {
    fn draw(&self, marks: &[Mark], scale: f32) -> Result<()> {
        // SAFETY: a live target with its own brushes, and every `BeginDraw` has its `EndDraw`.
        unsafe {
            self.target.BeginDraw();
            for mark in marks {
                self.dark.SetOpacity(mark.opacity);
                self.light.SetOpacity(mark.opacity);
                let outer = RADIUS + (STROKE + EDGE) / 2.0;
                let edge = circle(mark, outer * scale);
                let ring = circle(mark, RADIUS * scale);
                self.target
                    .DrawEllipse(&edge, &self.light, EDGE * scale, None);
                self.target
                    .DrawEllipse(&ring, &self.dark, STROKE * scale, None);
            }
            self.target.EndDraw(None, None)
        }
    }
}

fn circle(mark: &Mark, radius: f32) -> D2D1_ELLIPSE {
    let mut circle = D2D1_ELLIPSE {
        radiusX: radius,
        radiusY: radius,
        ..Default::default()
    };
    circle.point.X = mark.x;
    circle.point.Y = mark.y;
    circle
}
