//! The surface of the scene window.

use crate::win::given;
use stalker_capture::d3d::Device;
use windows::Win32::Foundation::{DXGI_STATUS_OCCLUDED, HWND};
use windows::Win32::Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_MWA_NO_ALT_ENTER, DXGI_MWA_NO_WINDOW_CHANGES, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1,
};
use windows::core::{Interface, Result};

const BUFFERS: u32 = 2;

/// It has to go before its window, and before its device.
pub(crate) struct Canvas {
    device: Device,
    /// `None` only while it is being dropped.
    chain: Option<IDXGISwapChain1>,
    view: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
}

impl Canvas {
    pub fn new(device: &Device, window: isize, size: (u32, u32)) -> Result<Self> {
        let description = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0.max(1),
            Height: size.1.max(1),
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: BUFFERS,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        let window = HWND(window as *mut _);
        // SAFETY: live interfaces, a description that outlives the call and a window that outlives the canvas.
        let chain = unsafe {
            let dxgi: IDXGIDevice = device.raw().cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let chain =
                factory.CreateSwapChainForHwnd(device.raw(), window, &description, None, None)?;
            // Alt+Enter would take it out of its window.
            factory.MakeWindowAssociation(
                window,
                DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES,
            )?;
            chain
        };
        Ok(Self {
            device: device.clone(),
            chain: Some(chain),
            view: None,
            size: (description.Width, description.Height),
        })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// What to draw on, with the size the window has now.
    pub fn view(&mut self, size: (u32, u32)) -> Result<ID3D11RenderTargetView> {
        let chain = given(self.chain.as_ref())?;
        if size != self.size {
            self.view = None;
            // SAFETY: nobody holds a buffer of the chain anymore, which is what this needs.
            unsafe {
                self.device.context().OMSetRenderTargets(None, None);
                chain.ResizeBuffers(
                    BUFFERS,
                    size.0,
                    size.1,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
            }
            self.size = size;
        }
        if let Some(view) = &self.view {
            return Ok(view.clone());
        }
        let mut view = None;
        // SAFETY: with this kind of chain the first buffer is always the one to draw on; the output outlives the
        // call.
        unsafe {
            let buffer: ID3D11Texture2D = chain.GetBuffer(0)?;
            self.device
                .raw()
                .CreateRenderTargetView(&buffer, None, Some(&mut view))?;
        }
        let view = given(view)?;
        self.view = Some(view.clone());
        Ok(view)
    }

    /// Shows what was drawn. `false` when nobody can see it, as with the session locked.
    pub fn present(&self) -> Result<bool> {
        let chain = given(self.chain.as_ref())?;
        // SAFETY: a live chain.
        let status = unsafe { chain.Present(0, DXGI_PRESENT(0)) };
        status.ok()?;
        Ok(status != DXGI_STATUS_OCCLUDED)
    }
}

/// The window takes another chain only when this one is really gone, and Direct3D leaves that for later.
impl Drop for Canvas {
    fn drop(&mut self) {
        self.view = None;
        self.chain = None;
        let context = self.device.context();
        // SAFETY: a live context. What is bound is set again each time something is drawn.
        unsafe {
            context.ClearState();
            context.Flush();
        }
    }
}
