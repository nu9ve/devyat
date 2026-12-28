//! The graphics device that capture, conversion and encoder share, so a picture never leaves the GPU.

use crate::com::{self, failed};
use crate::{Error, Result, code};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::core::Interface;

/// A Direct3D 11 device with video support. Clones are the same device.
///
/// **When it is lost** (driver update, reset, card removed) nothing made with it works again, the encoder
/// included, so a recording cannot go on in the same file. Each part reports it with
/// [`code::DEVICE_LOST`]; the recording ends as interrupted, its fragments already on disk still play, and the
/// next one starts with a new [`Device`].
#[derive(Clone, Debug)]
pub struct Device {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    adapter: String,
}

impl Device {
    pub fn new() -> Result<Self> {
        com::join_apartment()?;
        let mut device = None;
        let mut context = None;
        // SAFETY: both outputs outlive the call, and no software rasterizer is passed.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&[
                    D3D_FEATURE_LEVEL_11_1,
                    D3D_FEATURE_LEVEL_11_0,
                    D3D_FEATURE_LEVEL_10_1,
                ]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(|error| {
            failed(
                code::CAPTURE,
                "No se pudo usar la tarjeta gráfica para grabar video. Actualiza su controlador",
                &error,
            )
        })?;
        let (Some(device), Some(context)) = (device, context) else {
            return Err(Error::new(
                code::CAPTURE,
                "La tarjeta gráfica no entregó un dispositivo de video.",
            ));
        };
        // Capture, conversion and encoder use the immediate context from different threads.
        let shared: ID3D11Multithread = device.cast().map_err(|error| {
            failed(
                code::CAPTURE,
                "La tarjeta gráfica no permite varios hilos",
                &error,
            )
        })?;
        // SAFETY: a live interface; the call only returns the previous value.
        let _ = unsafe { shared.SetMultithreadProtected(true) };
        let adapter = adapter_name(&device).unwrap_or_default();
        Ok(Self {
            device,
            context,
            adapter,
        })
    }

    pub fn raw(&self) -> &ID3D11Device {
        &self.device
    }

    pub fn context(&self) -> &ID3D11DeviceContext {
        &self.context
    }

    /// The card's name, for messages. Empty when Windows does not say.
    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    /// The same device for WinRT.
    pub(crate) fn winrt(&self) -> windows::core::Result<IDirect3DDevice> {
        let dxgi: IDXGIDevice = self.device.cast()?;
        // SAFETY: a live DXGI device.
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()
    }

    /// Why the device no longer works, if it was lost.
    pub fn lost(&self) -> Option<Error> {
        // SAFETY: a live device.
        unsafe { self.device.GetDeviceRemovedReason() }
            .err()
            .map(|error| com::device_lost(&error))
    }
}

fn adapter_name(device: &ID3D11Device) -> windows::core::Result<String> {
    let dxgi: IDXGIDevice = device.cast()?;
    // SAFETY: live interfaces that return owned values.
    let description = unsafe { dxgi.GetAdapter()?.GetDesc()? };
    Ok(com::text(&description.Description))
}
