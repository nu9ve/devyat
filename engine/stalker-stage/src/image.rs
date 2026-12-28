//! Pictures as files: the background of a scene when it is read, and a preview when it is written.

use crate::texture::Rows;
use crate::win::{given, join_apartment};
use stalker_capture::d3d::Device;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, ID3D11Texture2D,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGR, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
    IWICImagingFactory, WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant,
    WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HSTRING, Interface, Result};

/// The longest side a background keeps. No screen of a call shows more.
const LONGEST: u32 = 3_840;

/// A picture of the scene, compressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jpeg {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// BGRA rows of its own.
pub(crate) struct Pixels {
    pub bytes: Vec<u8>,
    pub stride: u32,
    pub width: u32,
    pub height: u32,
}

impl Pixels {
    pub fn rows(&self) -> Rows<'_> {
        Rows {
            bytes: &self.bytes,
            stride: self.stride,
            width: self.width,
            height: self.height,
        }
    }

    /// Any picture Windows can open, over black where it is transparent.
    pub fn open(path: &Path) -> Result<Self> {
        let factory = factory()?;
        // SAFETY: the path and every output outlive the calls, and the buffer has the size that is asked for.
        unsafe {
            let decoder = factory.CreateDecoderFromFilename(
                &HSTRING::from(path),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )?;
            let mut picture: IWICBitmapSource = decoder.GetFrame(0)?.cast()?;
            let (mut width, mut height) = (0, 0);
            picture.GetSize(&mut width, &mut height)?;
            if width.max(height) > LONGEST {
                (width, height) = reduced(width, height, LONGEST);
                let small = factory.CreateBitmapScaler()?;
                small.Initialize(&picture, width, height, WICBitmapInterpolationModeFant)?;
                picture = small.cast()?;
            }
            let picture = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &picture)?;
            let stride = width * 4;
            let mut bytes = vec![0; stride as usize * height as usize];
            picture.CopyPixels(null(), stride, &mut bytes)?;
            Ok(Self {
                bytes,
                stride,
                width,
                height,
            })
        }
    }

    /// Brings a BGRA texture from the graphics card.
    pub fn read(device: &Device, texture: &ID3D11Texture2D) -> Result<Self> {
        let mut size = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: a live texture and an output that outlives the call.
        unsafe { texture.GetDesc(&mut size) };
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
        let copy = given(copy)?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures belong to this device and are equal in size and format. While it is mapped, the
        // copy has `RowPitch` bytes in each of its rows.
        let bytes = unsafe {
            let context = device.context();
            context.CopyResource(&copy, texture);
            context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let length = mapped.RowPitch as usize * size.Height as usize;
            let bytes = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), length).to_vec();
            context.Unmap(&copy, 0);
            bytes
        };
        Ok(Self {
            bytes,
            stride: mapped.RowPitch,
            width: size.Width,
            height: size.Height,
        })
    }

    pub fn jpeg(&self) -> Result<Jpeg> {
        let factory = factory()?;
        // SAFETY: `bytes` holds `height` rows of `stride` bytes and WIC copies them, and the outputs outlive the
        // calls.
        unsafe {
            let whole = factory.CreateBitmapFromMemory(
                self.width,
                self.height,
                &GUID_WICPixelFormat32bppBGR,
                self.stride,
                &self.bytes,
            )?;
            let mut format = GUID_WICPixelFormat24bppBGR;
            let picture = WICConvertBitmapSource(&format, &whole)?;
            let stream = given(SHCreateMemStream(None))?;
            let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut page = None;
            encoder.CreateNewFrame(&mut page, null_mut())?;
            let page = given(page)?;
            page.Initialize(None)?;
            page.SetSize(self.width, self.height)?;
            page.SetPixelFormat(&mut format)?;
            page.WriteSource(&picture, null())?;
            page.Commit()?;
            encoder.Commit()?;
            Ok(Jpeg {
                bytes: contents(&stream)?,
                width: self.width,
                height: self.height,
            })
        }
    }
}

fn factory() -> Result<IWICImagingFactory> {
    join_apartment()?;
    // SAFETY: COM is ready; the call returns an owned interface.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// The size with its longest side in `longest`, never enlarged.
pub(crate) fn reduced(width: u32, height: u32, longest: u32) -> (u32, u32) {
    let (width, height) = (f64::from(width), f64::from(height));
    let scale = (f64::from(longest) / width.max(height)).min(1.0);
    let side = |side: f64| ((side * scale).round() as u32).max(1);
    (side(width), side(height))
}

fn contents(stream: &IStream) -> Result<Vec<u8>> {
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

    #[test]
    fn a_picture_is_reduced_and_never_enlarged() {
        assert_eq!(reduced(3_840, 2_160, 640), (640, 360));
        assert_eq!(reduced(1_080, 1_920, 640), (360, 640));
        assert_eq!(reduced(320, 180, 640), (320, 180));
        assert_eq!(reduced(8_000, 2, 640), (640, 1));
    }

    /// Only WIC: no graphics card. What is written can be read again.
    #[test]
    fn pixels_become_a_file_and_come_back() {
        let pixels = Pixels {
            bytes: [200, 100, 50, 0].repeat(64 * 36),
            stride: 64 * 4,
            width: 64,
            height: 36,
        };
        let jpeg = pixels.jpeg().unwrap();
        assert_eq!((jpeg.width, jpeg.height), (64, 36));
        assert_eq!(jpeg.bytes[..3], [0xFF, 0xD8, 0xFF]);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("fondo.jpg");
        std::fs::write(&path, &jpeg.bytes).unwrap();
        let read = Pixels::open(&path).unwrap();
        assert_eq!((read.width, read.height, read.stride), (64, 36, 256));
        for (read, written) in read.bytes[..4].iter().zip([200u8, 100, 50, 255]) {
            assert!(read.abs_diff(written) < 6, "{read} is not {written}");
        }
    }

    #[test]
    fn what_is_not_a_picture_does_not_open() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("fondo.png");
        std::fs::write(&path, b"no").unwrap();
        assert!(Pixels::open(&path).is_err());
    }
}
