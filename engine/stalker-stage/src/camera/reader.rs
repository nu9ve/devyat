//! One open camera. Each picture is asked for only after the last one was kept, so they never pile up: a camera that
//! goes faster than Stalker loses pictures by itself.

use super::callback::{Reading, callback};
use super::format::{Format, choose};
use crate::lock;
use crate::texture::{Latest, Rows, Shared};
use crate::win::{MediaFoundation, given};
use stalker_capture::d3d::Device;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFMediaSource, IMFMediaType,
    IMFSample, IMFSourceReader, IMFSourceReaderEx, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_E_INVALIDMEDIATYPE,
    MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_LOW_LATENCY, MF_MT_DEFAULT_STRIDE,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_ASYNC_CALLBACK, MF_SOURCE_READER_D3D_MANAGER,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFCreateAttributes,
    MFCreateDXGIDeviceManager, MFCreateDeviceSource, MFCreateMediaType,
    MFCreateSourceReaderFromMediaSource, MFMediaType_Video, MFVideoFormat_H264, MFVideoFormat_MJPG,
    MFVideoFormat_RGB32,
};
use windows::core::{HRESULT, HSTRING, Interface, Result};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
/// How long a camera that is being closed may take to say that it gives nothing more.
const LAST_PICTURE: Duration = Duration::from_secs(2);

/// What a camera says while it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Told {
    /// A first picture arrived.
    Started,
    /// Nothing more will come.
    Failed(HRESULT),
}

/// Dropping it closes the camera, and returns when it is off.
pub(super) struct Reader {
    link: Arc<Link>,
    source: IMFMediaSource,
    manager: Option<IMFDXGIDeviceManager>,
    /// Last, after everything that uses it.
    _media: MediaFoundation,
}

struct Agile(IMFSourceReader);

// SAFETY: a source reader is free-threaded, and Stalker makes it in the multithreaded apartment.
unsafe impl Send for Agile {}

/// What the threads of Media Foundation and the one of the camera share.
struct Link {
    /// It leaves when the camera closes: the reader holds the callback, which holds this.
    reader: Mutex<Option<Agile>>,
    layout: Mutex<Layout>,
    latest: Arc<Latest>,
    told: Box<dyn Fn(Told) + Send + Sync>,
    has_started: AtomicBool,
    is_over: AtomicBool,
    is_flushed: Mutex<bool>,
    flushed: Condvar,
}

/// How a picture is in memory. A negative stride goes from the bottom up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Layout {
    width: u32,
    height: u32,
    stride: i32,
}

impl Reader {
    /// Opens the camera and asks for its first picture. With a graphics card, the conversion is done in it.
    pub fn open(
        id: &str,
        graphics: Option<&Device>,
        latest: &Arc<Latest>,
        told: impl Fn(Told) + Send + Sync + 'static,
    ) -> Result<Self> {
        let media = MediaFoundation::start()?;
        let manager = graphics.map(manager).transpose()?;
        let source = source(id)?;
        let link = Arc::new(Link {
            reader: Mutex::default(),
            layout: Mutex::default(),
            latest: Arc::clone(latest),
            told: Box::new(told),
            has_started: AtomicBool::new(false),
            is_over: AtomicBool::new(false),
            is_flushed: Mutex::new(false),
            flushed: Condvar::new(),
        });
        // From here on, dropping it turns the camera off.
        let camera = Self {
            link,
            source,
            manager,
            _media: media,
        };
        let reader = camera.reader()?;
        *lock(&camera.link.layout) = layout(&reader)?;
        *lock(&camera.link.reader) = Some(Agile(reader));
        camera.link.ask()?;
        Ok(camera)
    }

    fn reader(&self) -> Result<IMFSourceReader> {
        let reading: Arc<dyn Reading> = Arc::clone(&self.link) as _;
        let attributes = attributes(4)?;
        // SAFETY: live interfaces and constant keys; the media type outlives the calls that copy it.
        unsafe {
            attributes.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &callback(reading))?;
            attributes.SetUINT32(&MF_LOW_LATENCY, 1)?;
            match &self.manager {
                Some(manager) => {
                    attributes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, manager)?;
                    attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                    attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
                }
                None => attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?,
            }
            let reader = MFCreateSourceReaderFromMediaSource(&self.source, &attributes)?;
            reader.SetStreamSelection(ALL, false)?;
            reader.SetStreamSelection(VIDEO, true)?;
            // Without a list of formats, the camera keeps its own.
            if let Some(format) = choose(&formats(&reader)) {
                let native = reader.GetNativeMediaType(VIDEO, format.index)?;
                reader
                    .cast::<IMFSourceReaderEx>()?
                    .SetNativeMediaType(VIDEO, &native)?;
            }
            let wanted = MFCreateMediaType()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(VIDEO, None, &wanted)?;
            Ok(reader)
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.link.is_over.store(true, Ordering::Release);
        let reader = lock(&self.link.reader).take();
        if let Some(Agile(reader)) = reader {
            // SAFETY: a live reader.
            if unsafe { reader.Flush(ALL) }.is_ok() {
                self.link.wait_flushed();
            }
        }
        // SAFETY: a live source that nobody reads anymore. This turns the camera off.
        let _ = unsafe { self.source.Shutdown() };
    }
}

impl Link {
    /// Asks for the next picture; the answer comes to [`Reading::read`].
    fn ask(&self) -> Result<()> {
        let reader = lock(&self.reader)
            .as_ref()
            .map(|Agile(reader)| reader.clone());
        let Some(reader) = reader else {
            return Ok(());
        };
        // SAFETY: a live reader with a callback, which takes no outputs.
        unsafe { reader.ReadSample(VIDEO, 0, None, None, None, None) }
    }

    fn wait_flushed(&self) {
        let _is_flushed = self
            .flushed
            .wait_timeout_while(lock(&self.is_flushed), LAST_PICTURE, |is_flushed| {
                !*is_flushed
            })
            .unwrap_or_else(PoisonError::into_inner);
    }

    fn answer(&self, status: HRESULT, flags: u32, sample: Option<&IMFSample>) -> Result<()> {
        status.ok()?;
        let has = |flag: i32| flags & flag as u32 != 0;
        if has(MF_SOURCE_READERF_ERROR.0) || has(MF_SOURCE_READERF_ENDOFSTREAM.0) {
            return Err(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED.into());
        }
        if has(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0) {
            let reader = lock(&self.reader)
                .as_ref()
                .map(|Agile(reader)| reader.clone());
            if let Some(reader) = reader {
                *lock(&self.layout) = layout(&reader)?;
            }
        }
        if let Some(sample) = sample {
            self.keep(sample)?;
            if !self.has_started.swap(true, Ordering::AcqRel) {
                (self.told)(Told::Started);
            }
        }
        self.ask()
    }

    fn keep(&self, sample: &IMFSample) -> Result<()> {
        let layout = *lock(&self.layout);
        // SAFETY: a live sample, and outputs that outlive the calls. A resource that is asked for by the id of a
        // texture is a texture, which is what `Option` holds.
        unsafe {
            let first = sample.GetBufferByIndex(0)?;
            if let Ok(buffer) = first.cast::<IMFDXGIBuffer>() {
                let mut texture: Option<ID3D11Texture2D> = None;
                buffer.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
                let picture = Shared {
                    texture: &given(texture)?,
                    subresource: buffer.GetSubresourceIndex()?,
                    width: layout.width,
                    height: layout.height,
                };
                return self.latest.take(&picture, &[]);
            }
        }
        // SAFETY: while a buffer is locked it holds the rows that its pitch, or the type of the reader, says.
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            if let Ok(plane) = buffer.cast::<IMF2DBuffer>() {
                let (mut first, mut pitch) = (std::ptr::null_mut(), 0);
                plane.Lock2D(&mut first, &mut pitch)?;
                let kept = self.upload(first, pitch, layout);
                plane.Unlock2D()?;
                return kept;
            }
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut start, None, Some(&mut length))?;
            let row = layout.stride.unsigned_abs() as usize;
            let rows = layout.height as usize;
            let kept = if rows > 0 && length as usize >= row * rows {
                let first = if layout.stride < 0 {
                    start.add(row * (rows - 1))
                } else {
                    start
                };
                self.upload(first, layout.stride, layout)
            } else {
                Err(MF_E_INVALIDMEDIATYPE.into())
            };
            buffer.Unlock()?;
            kept
        }
    }

    /// # Safety
    /// `first` is the top row of a picture as `layout` says, and each next one is `pitch` bytes away.
    unsafe fn upload(&self, first: *const u8, pitch: i32, layout: Layout) -> Result<()> {
        let row = layout.width as usize * 4;
        let rows = layout.height as usize;
        let stride = pitch.unsigned_abs() as usize;
        if first.is_null() || rows == 0 || stride < row {
            return Err(MF_E_INVALIDMEDIATYPE.into());
        }
        let picture = |bytes: &[u8], stride: usize| {
            self.latest.upload(&Rows {
                bytes,
                stride: stride as u32,
                width: layout.width,
                height: layout.height,
            })
        };
        if pitch > 0 {
            // SAFETY: by this function's contract, up to the last pixel of the last row.
            let bytes = unsafe { std::slice::from_raw_parts(first, stride * (rows - 1) + row) };
            return picture(bytes, stride);
        }
        let mut bytes = Vec::with_capacity(row * rows);
        for index in 0..rows {
            // SAFETY: by this function's contract; the rows go down in memory.
            bytes.extend_from_slice(unsafe {
                std::slice::from_raw_parts(first.sub(stride * index), row)
            });
        }
        picture(&bytes, row)
    }
}

impl Reading for Link {
    fn read(&self, status: HRESULT, flags: u32, sample: Option<&IMFSample>) {
        if self.is_over.load(Ordering::Acquire) {
            return;
        }
        if let Err(error) = self.answer(status, flags, sample)
            && !self.is_over.load(Ordering::Acquire)
        {
            (self.told)(Told::Failed(error.code()));
        }
    }

    fn flushed(&self) {
        *lock(&self.is_flushed) = true;
        self.flushed.notify_all();
    }
}

pub(super) fn attributes(room: u32) -> Result<IMFAttributes> {
    let mut made = None;
    // SAFETY: the output outlives the call.
    unsafe { MFCreateAttributes(&mut made, room) }?;
    given(made)
}

fn source(id: &str) -> Result<IMFMediaSource> {
    let attributes = attributes(2)?;
    // SAFETY: constant keys and a string that outlives the calls.
    unsafe {
        attributes.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        attributes.SetString(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            &HSTRING::from(id),
        )?;
        MFCreateDeviceSource(&attributes)
    }
}

fn manager(device: &Device) -> Result<IMFDXGIDeviceManager> {
    let (mut token, mut manager) = (0, None);
    // SAFETY: the outputs outlive the call, and the device is protected for several threads since it was made.
    unsafe {
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = given(manager)?;
        manager.ResetDevice(device.raw(), token)?;
        Ok(manager)
    }
}

/// Two numbers in one attribute: the first is in the upper half.
fn pair(kind: &IMFMediaType, key: &windows::core::GUID) -> Option<(u32, u32)> {
    // SAFETY: a live type and a constant key.
    let both = unsafe { kind.GetUINT64(key) }.ok()?;
    Some(((both >> 32) as u32, both as u32))
}

fn formats(reader: &IMFSourceReader) -> Vec<Format> {
    (0..)
        .map_while(|index| {
            // SAFETY: a live reader. It fails after the last one.
            let kind = unsafe { reader.GetNativeMediaType(VIDEO, index) }.ok()?;
            let (width, height) = pair(&kind, &MF_MT_FRAME_SIZE).unwrap_or_default();
            let (count, seconds) = pair(&kind, &MF_MT_FRAME_RATE).unwrap_or_default();
            // SAFETY: as in `pair`.
            let subtype = unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }.unwrap_or_default();
            Some(Format {
                index,
                width,
                height,
                frames_per_second: f64::from(count) / f64::from(seconds.max(1)),
                is_raw: ![MFVideoFormat_MJPG, MFVideoFormat_H264].contains(&subtype),
            })
        })
        .collect()
}

fn layout(reader: &IMFSourceReader) -> Result<Layout> {
    // SAFETY: a live reader.
    let kind = unsafe { reader.GetCurrentMediaType(VIDEO) }?;
    let (width, height) =
        pair(&kind, &MF_MT_FRAME_SIZE).ok_or(windows::core::Error::from(MF_E_INVALIDMEDIATYPE))?;
    // SAFETY: as in `pair`. The attribute is a signed number kept as unsigned.
    let stride = unsafe { kind.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
        .ok()
        .map(|stride| stride as i32)
        .filter(|stride| *stride != 0)
        // RGB without a stride goes from the bottom up.
        .unwrap_or(-(width as i32 * 4));
    Ok(Layout {
        width,
        height,
        stride,
    })
}
