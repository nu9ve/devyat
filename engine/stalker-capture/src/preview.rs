//! A small picture of what a preset would record.

use crate::com::{self, failed};
use crate::convert::describe;
use crate::d3d::Device;
use crate::screen::{CapturedFrame, ScreenCapture, ScreenOptions, ScreenSink};
use crate::sources::Sources;
use crate::{Error, Result, code};
use stalker_session::{CaptureMode, RecordingPreset};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGR, IWICBitmap, IWICImagingFactory, WICBitmapEncoderNoCache,
    WICBitmapInterpolationModeFant, WICConvertBitmapSource,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::Error as WindowsError;

/// Longest side of the picture, in pixels.
const LONGEST: f64 = 960.0;
/// Windows delivers the current picture of a source at once. More than this means it has none.
const PATIENCE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The region over the picture, as `[x, y, width, height]` from 0 to 1.
    pub highlight: Option<[f64; 4]>,
    /// Size of the source, to draw a region over it in points.
    pub points: (f64, f64),
}

impl Preview {
    /// Captures one picture of the primary source of a preset. It takes tenths of a second and leaves nothing
    /// running.
    pub fn capture(device: &Device, preset: &RecordingPreset) -> Result<Self> {
        let resolution = Sources::for_preset(preset).resolve(preset, true)?;
        let target = resolution
            .screens
            .first()
            .ok_or_else(|| Error::new(code::CAPTURE, "No hay fuente para la vista previa."))?;
        let geometry = &target.screen.geometry;
        let points = (geometry.width.0, geometry.height.0);
        let (first, frames) = sync_channel(1);
        let options = ScreenOptions::from(preset);
        let capture = ScreenCapture::start(device, target, options, Arc::new(First(first)))?;
        let frame = frames.recv_timeout(PATIENCE).unwrap_or_else(|_| {
            Err(Error::new(
                code::CAPTURE,
                "La fuente no entregó ninguna imagen. Si la ventana está minimizada, ábrela.",
            ))
        })?;
        let picture = read(device, &frame);
        drop(frame);
        drop(capture);
        let (jpeg, width, height) =
            picture
                .and_then(|picture| picture.jpeg())
                .map_err(|error| {
                    failed(code::CAPTURE, "No se pudo preparar la vista previa", &error)
                })?;
        Ok(Self {
            jpeg,
            width,
            height,
            highlight: highlight(preset, points),
            points,
        })
    }
}

/// Keeps the first thing that arrives.
struct First(SyncSender<Result<CapturedFrame>>);

impl ScreenSink for First {
    fn frame(&self, frame: CapturedFrame) {
        // When it is full, the frame comes back in the error and is released here.
        let _ = self.0.try_send(Ok(frame));
    }

    fn ended(&self, error: Error) {
        let _ = self.0.try_send(Err(error));
    }
}

fn highlight(preset: &RecordingPreset, points: (f64, f64)) -> Option<[f64; 4]> {
    let is_region = preset.capture_mode == CaptureMode::Region;
    (is_region && points.0 > 0.0 && points.1 > 0.0).then(|| {
        let region = &preset.region;
        [
            region.x.0 / points.0,
            region.y.0 / points.1,
            region.width.0 / points.0,
            region.height.0 / points.1,
        ]
    })
}

/// The size of the picture: the shape of the source, never enlarged.
fn reduced(width: u32, height: u32) -> (u32, u32) {
    let (width, height) = (f64::from(width), f64::from(height));
    let scale = (LONGEST / width.max(height)).min(1.0);
    let side = |side: f64| ((side * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// BGRA rows in memory.
struct Pixels {
    bytes: Vec<u8>,
    stride: u32,
    width: u32,
    height: u32,
}

/// Brings a captured picture from the graphics card.
fn read(device: &Device, frame: &CapturedFrame) -> windows::core::Result<Pixels> {
    let size = describe(frame.texture());
    let description = D3D11_TEXTURE2D_DESC {
        MipLevels: 1,
        ArraySize: 1,
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
        ..size
    };
    let mut copy = None;
    // SAFETY: the description and the output outlive the call.
    unsafe {
        device
            .raw()
            .CreateTexture2D(&description, None, Some(&mut copy))
    }?;
    let copy = copy.ok_or_else(WindowsError::empty)?;
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: both textures belong to this device and are equal in size and format. While it is mapped, the copy
    // has `RowPitch` bytes in each of its rows.
    let bytes = unsafe {
        let context = device.context();
        context.CopyResource(&copy, frame.texture());
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let length = mapped.RowPitch as usize * size.Height as usize;
        let bytes = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), length).to_vec();
        context.Unmap(&copy, 0);
        bytes
    };
    Ok(Pixels {
        bytes,
        stride: mapped.RowPitch,
        width: size.Width.min(frame.width().unsigned_abs()),
        height: size.Height.min(frame.height().unsigned_abs()),
    })
}

impl Pixels {
    /// Reduces and compresses the picture. Returns the file and its size.
    fn jpeg(&self) -> windows::core::Result<(Vec<u8>, u32, u32)> {
        com::join_apartment().map_err(|_| WindowsError::empty())?;
        let (width, height) = reduced(self.width, self.height);
        // SAFETY: COM is ready, `bytes` holds `height` rows of `stride` bytes and WIC copies them, and the
        // outputs outlive the calls.
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let whole: IWICBitmap = factory.CreateBitmapFromMemory(
                self.width,
                self.height,
                &GUID_WICPixelFormat32bppBGR,
                self.stride,
                &self.bytes,
            )?;
            let small = factory.CreateBitmapScaler()?;
            small.Initialize(&whole, width, height, WICBitmapInterpolationModeFant)?;
            let mut format = GUID_WICPixelFormat24bppBGR;
            let small = WICConvertBitmapSource(&format, &small)?;
            let stream = SHCreateMemStream(None).ok_or_else(WindowsError::empty)?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut page = None;
            encoder.CreateNewFrame(&mut page, null_mut())?;
            let page = page.ok_or_else(WindowsError::empty)?;
            page.Initialize(None)?;
            page.SetSize(width, height)?;
            page.SetPixelFormat(&mut format)?;
            page.WriteSource(&small, null())?;
            page.Commit()?;
            encoder.Commit()?;
            Ok((contents(&stream)?, width, height))
        }
    }
}

fn contents(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    let mut information = STATSTG::default();
    // SAFETY: a live stream, and an output that outlives the call and holds no name.
    unsafe {
        stream.Stat(&mut information, STATFLAG_NONAME)?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
    }
    let mut bytes = vec![0u8; information.cbSize as usize];
    let mut read = 0;
    // SAFETY: the buffer has the length it says.
    unsafe {
        stream.Read(
            bytes.as_mut_ptr().cast(),
            bytes.len() as u32,
            Some(&mut read),
        )
    }
    .ok()?;
    bytes.truncate(read as usize);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use stalker_session::{CaptureRegion, Real};

    #[test]
    fn a_preview_fits_in_960_and_is_never_enlarged() {
        assert_eq!(reduced(3_840, 2_160), (960, 540));
        assert_eq!(reduced(1_080, 1_920), (540, 960));
        assert_eq!(reduced(640, 360), (640, 360));
        assert_eq!(reduced(8_000, 2), (960, 1));
    }

    #[test]
    fn only_a_region_is_highlighted() {
        let mut preset = RecordingPreset::new("Prueba").unwrap();
        assert_eq!(highlight(&preset, (1_920.0, 1_080.0)), None);
        preset.capture_mode = CaptureMode::Region;
        preset.region = CaptureRegion {
            x: Real(480.0),
            y: Real(270.0),
            width: Real(960.0),
            height: Real(540.0),
        };
        assert_eq!(
            highlight(&preset, (1_920.0, 1_080.0)),
            Some([0.25, 0.25, 0.5, 0.5])
        );
    }

    /// The compression uses only WIC: no screen and no graphics card.
    #[test]
    fn pixels_become_a_jpeg() {
        let picture = Pixels {
            bytes: vec![200; 1_984 * 4 * 1_000],
            stride: 1_984 * 4,
            width: 1_920,
            height: 1_000,
        };
        let (jpeg, width, height) = picture.jpeg().unwrap();
        assert_eq!((width, height), (960, 500));
        assert_eq!(jpeg[..3], [0xFF, 0xD8, 0xFF]);
        assert_eq!(jpeg[jpeg.len() - 2..], [0xFF, 0xD9]);
    }
}
