//! The movie: a hardware encoder and the fragmented MP4 it writes to, through the sink writer of Media
//! Foundation.
//!
//! Fragments are what make a cut survivable: each one carries its own index, so a file that was never closed
//! plays up to the last one that reached the disk.

use crate::clicks::ClickView;
use crate::com::failed;
use crate::convert::{Converter, Picture, describe};
use crate::d3d::Device;
use crate::geometry::PixelRect;
use crate::media_types::{
    CHANNELS, MediaFoundation, VideoFormat, aac, attributes, pcm, pcm_sample,
};
use crate::paint::Painter;
use crate::screen::CapturedFrame;
use crate::{Error, Result, aac as sound, code};
use stalker_session::VideoCodec;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::Duration;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_VIDEO_ENCODER, D3D11_USAGE_DEFAULT, ID3D11Texture2D,
};
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonMaxBitRate, CODECAPI_AVEncCommonMeanBitRate,
    CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVDefaultBPictureCount,
    CODECAPI_AVEncMPVGOPSize, CODECAPI_AVEncVideoForceKeyFrame, ICodecAPI, IMF2DBuffer,
    IMFActivate, IMFAttributes, IMFByteStream, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFSample,
    IMFSinkWriter, IMFSinkWriterEx, IMFVideoSampleAllocatorEx, MF_ACCESSMODE_READWRITE,
    MF_E_SAMPLEALLOCATOR_EMPTY, MF_FILEFLAGS_NONE, MF_OPENMODE_FAIL_IF_EXIST,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SA_D3D11_BINDFLAGS, MF_SA_D3D11_USAGE,
    MF_SINK_WRITER_D3D_MANAGER, MF_SINK_WRITER_DISABLE_THROTTLING, MF_TRANSCODE_CONTAINERTYPE,
    MF_TRANSFORM_ASYNC, MFCreateDXGIDeviceManager, MFCreateFile, MFCreateSinkWriterFromURL,
    MFCreateVideoSampleAllocatorEx, MFMediaType_Video, MFT_CATEGORY_VIDEO_ENCODER,
    MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_HARDWARE_URL_Attribute,
    MFT_REGISTER_TYPE_INFO, MFTEnumEx, MFTranscodeContainerType_FMPEG4, MFVideoFormat_NV12,
    eAVEncCommonRateControlMode_PeakConstrainedVBR,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{Error as WindowsError, GUID, HSTRING, Interface, PCWSTR};

/// Converted pictures alive at once: the one shown now plus those inside the encoder.
const PICTURES: u32 = 12;
/// How long a new picture waits for the encoder to give one back before it counts as dropped.
const BUSY: Duration = Duration::from_millis(12);

pub(crate) struct MovieFormat {
    pub path: PathBuf,
    pub video: VideoFormat,
    pub crop: Option<PixelRect>,
    pub has_audio: bool,
    /// The clicks to draw over the picture.
    pub clicks: Option<ClickView>,
}

/// An open movie. It lives whole in the thread that made it: Media Foundation objects do not move between
/// threads here.
pub(crate) struct Movie {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    keys: Option<ICodecAPI>,
    converter: Converter,
    painter: Option<Painter>,
    /// Why the clicks are not drawn any more.
    unpainted: Option<Error>,
    pictures: Pictures,
    device: Device,
    /// Closed by hand, after the writer finishes with it.
    file: IMFByteStream,
    _manager: IMFDXGIDeviceManager,
    /// The last to go: everything above needs it.
    _running: MediaFoundation,
}

impl Movie {
    /// Creates the file and gets everything ready. It leaves no file behind when it fails.
    pub fn create(device: &Device, format: &MovieFormat) -> Result<Self> {
        // Kept to the end: after a failure the file still has to be closed.
        let _running = MediaFoundation::start().map_err(|error| {
            failed(
                code::WRITER,
                "No se pudo iniciar Media Foundation. En Windows N falta el Media Feature Pack",
                &error,
            )
        })?;
        if !has_hardware_encoder(&format.video) {
            return Err(no_encoder(&format.video, None));
        }
        // SAFETY: the path outlives the call. An existing file makes it fail instead of being replaced.
        let file = unsafe {
            MFCreateFile(
                MF_ACCESSMODE_READWRITE,
                MF_OPENMODE_FAIL_IF_EXIST,
                MF_FILEFLAGS_NONE,
                &HSTRING::from(format.path.as_path()),
            )
        }
        .map_err(|error| {
            let what = format!("No se pudo crear {}", file_name(&format.path));
            failed(code::WRITER, &what, &error)
        })?;
        let movie = Self::open(device, format, &file);
        if movie.is_err() {
            // SAFETY: a live stream that nothing writes to any more.
            let _ = unsafe { file.Close() };
            let _ = std::fs::remove_file(&format.path);
        }
        movie
    }

    fn open(device: &Device, format: &MovieFormat, file: &IMFByteStream) -> Result<Self> {
        let wrong = |error: WindowsError| {
            failed(
                code::WRITER,
                "No se pudo preparar el archivo de video",
                &error,
            )
        };
        // Declared first so that it is dropped last if something fails.
        let running = MediaFoundation::start().map_err(wrong)?;
        let video = &format.video;
        let size = (video.width, video.height);
        let converter =
            Converter::new(device, format.crop, size, video.frames_per_second).map_err(wrong)?;
        if !converter.is_supported().map_err(wrong)? {
            return Err(Error::new(
                code::WRITER,
                format!(
                    "La tarjeta gráfica no convierte la imagen a {} × {}.",
                    video.width, video.height
                ),
            ));
        }
        let manager = device_manager(device).map_err(wrong)?;
        let writer = sink_writer(file, &manager).map_err(wrong)?;
        let unsupported = |error: WindowsError| no_encoder(video, Some(&error));
        let video_stream = add_video(&writer, video).map_err(unsupported)?;
        if !uses_hardware(&writer, video_stream) {
            return Err(no_encoder(video, None));
        }
        let audio = if format.has_audio {
            Some(add_audio(&writer).map_err(|error| {
                failed(code::WRITER, "No se pudo preparar el audio AAC", &error)
            })?)
        } else {
            None
        };
        let pictures = Pictures::new(&manager, video).map_err(wrong)?;
        // SAFETY: a live writer with its streams set.
        unsafe { writer.BeginWriting() }.map_err(unsupported)?;
        let (painter, unpainted) = match &format.clicks {
            Some(clicks) => match Painter::new(device, clicks.clone()) {
                Ok(painter) => (Some(painter), None),
                Err(error) => (None, Some(not_painted(&error))),
            },
            None => (None, None),
        };
        Ok(Self {
            painter,
            unpainted,
            keys: key_control(&writer, video_stream),
            writer,
            video: video_stream,
            audio,
            converter,
            pictures,
            device: device.clone(),
            file: file.clone(),
            _manager: manager,
            _running: running,
        })
    }

    /// Converts a frame, with the clicks of its time. `None` when the encoder is behind and has every picture.
    pub fn convert(&mut self, frame: &CapturedFrame) -> Result<Option<IMFSample>> {
        let painted = self.paint(|painter| painter.paint(frame));
        self.draw(painted.as_ref().unwrap_or(frame))
    }

    /// The last frame again, with the clicks of another time: over a still screen, nothing else makes their
    /// circles fade.
    pub fn refresh(&mut self, ticks: i64) -> Result<Option<IMFSample>> {
        match self.paint(|painter| painter.repaint(ticks)) {
            Some(frame) => self.draw(&frame),
            None => Ok(None),
        }
    }

    /// When the picture shown at `after` has to change because of a click, `step` later at least. In ticks of
    /// the clock.
    pub fn next_click(&self, after: i64, step: i64) -> Option<i64> {
        self.painter.as_ref()?.clicks().next_change(after, step)
    }

    /// Why the clicks stopped being drawn, once. The movie goes on without them.
    pub fn take_unpainted(&mut self) -> Option<Error> {
        self.unpainted.take()
    }

    fn paint(
        &mut self,
        work: impl FnOnce(&mut Painter) -> windows::core::Result<Option<CapturedFrame>>,
    ) -> Option<CapturedFrame> {
        match work(self.painter.as_mut()?) {
            Ok(painted) => painted,
            Err(error) => {
                self.painter = None;
                self.unpainted = Some(not_painted(&error));
                None
            }
        }
    }

    fn draw(&mut self, frame: &CapturedFrame) -> Result<Option<IMFSample>> {
        let drawn = self.pictures.take().and_then(|taken| {
            let Some((sample, picture)) = taken else {
                return Ok(None);
            };
            self.converter.draw(frame, &picture)?;
            Ok(Some(sample))
        });
        drawn.map_err(stopped)
    }

    /// A second picture equal to `sample`, which the encoder may still be reading.
    pub fn repeat(&self, sample: &IMFSample) -> Result<Option<IMFSample>> {
        let copied = self.pictures.take().and_then(|taken| {
            let Some((copy, target)) = taken else {
                return Ok(None);
            };
            let source = picture_of(sample)?;
            // SAFETY: two textures of this device with the same size and format, and their own slices.
            unsafe {
                self.device.context().CopySubresourceRegion(
                    &target.texture,
                    target.slice,
                    0,
                    0,
                    0,
                    &source.texture,
                    source.slice,
                    None,
                );
            }
            Ok(Some(copy))
        });
        copied.map_err(stopped)
    }

    /// Hands a picture to the encoder. Times in ticks.
    pub fn write_picture(
        &self,
        sample: &IMFSample,
        time: i64,
        duration: i64,
        is_key: bool,
    ) -> Result<()> {
        if is_key && let Some(keys) = &self.keys {
            // SAFETY: a live interface; the value outlives the call. The encoder also makes key frames on its
            // own, so one that ignores the request still gives a good file.
            let _ =
                unsafe { keys.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32)) };
        }
        // SAFETY: a live sample that is not written again, and a live writer.
        unsafe {
            sample
                .SetSampleTime(time)
                .and_then(|()| sample.SetSampleDuration(duration.max(1)))
                .and_then(|()| self.writer.WriteSample(self.video, sample))
        }
        .map_err(stopped)
    }

    /// Hands interleaved sound to the encoder. `start` is its first frame in the file.
    pub fn write_sound(&self, samples: &[i16], start: i64) -> Result<()> {
        let Some(audio) = self.audio.filter(|_| !samples.is_empty()) else {
            return Ok(());
        };
        let end = start + (samples.len() / CHANNELS) as i64;
        let time = sound::time_of(start);
        pcm_sample(samples, time, sound::time_of(end) - time)
            // SAFETY: a live sample and a live writer.
            .and_then(|sample| unsafe { self.writer.WriteSample(audio, &sample) })
            .map_err(stopped)
    }

    /// Asks Windows to put on the disk what is already written, so that a power cut loses little.
    pub fn flush(&self) {
        // SAFETY: a live stream. If it cannot now, the next one will.
        let _ = unsafe { self.file.Flush() };
    }

    /// Waits for the encoder, closes the last fragment and the file.
    pub fn finish(self) -> Result<()> {
        // SAFETY: a live writer, not used again; then the stream, which it no longer needs and may have closed.
        let finished = unsafe {
            let finished = self.writer.Finalize();
            let _ = self.file.Close();
            finished
        };
        finished.map_err(|error| failed(code::WRITER, "No se pudo cerrar el video", &error))
    }

    /// Closes the file without waiting for anything.
    pub fn abandon(self) {
        // SAFETY: a live stream; the writer is not used again.
        let _ = unsafe { self.file.Close() };
    }
}

fn not_painted(error: &WindowsError) -> Error {
    failed(
        code::WRITER,
        "Los clics no se dibujaron en todo el video",
        error,
    )
}

fn stopped(error: WindowsError) -> Error {
    failed(code::WRITER, "El video dejó de grabarse", &error)
}

fn no_encoder(video: &VideoFormat, error: Option<&WindowsError>) -> Error {
    let codec = match video.codec {
        VideoCodec::H264 => "H264",
        VideoCodec::Hevc => "HEVC",
    };
    let message = format!(
        "El equipo no soporta {codec} por hardware a {} × {}. Hace falta una tarjeta gráfica con codificador \
         {codec} y su controlador al día",
        video.width, video.height
    );
    match error {
        Some(error) => failed(code::NO_ENCODER, &message, error),
        None => Error::new(code::NO_ENCODER, format!("{message}.")),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Whether some hardware encoder is installed for the codec.
fn has_hardware_encoder(video: &VideoFormat) -> bool {
    let kind = |subtype| MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: subtype,
    };
    let (input, output) = (kind(MFVideoFormat_NV12), kind(video.subtype()));
    let mut found: *mut Option<IMFActivate> = null_mut();
    let mut count = 0;
    // SAFETY: the types and outputs outlive the call. The array is ours after it: each entry is released once and
    // then the array itself.
    unsafe {
        let result = MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&input),
            Some(&output),
            &mut found,
            &mut count,
        );
        if result.is_err() || found.is_null() {
            return false;
        }
        for index in 0..count as usize {
            drop(found.add(index).read());
        }
        CoTaskMemFree(Some(found.cast_const().cast()));
    }
    count > 0
}

fn device_manager(device: &Device) -> windows::core::Result<IMFDXGIDeviceManager> {
    let (mut token, mut manager) = (0, None);
    // SAFETY: the outputs outlive the call, and the device is protected for several threads.
    unsafe {
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(WindowsError::empty)?;
        manager.ResetDevice(device.raw(), token)?;
        Ok(manager)
    }
}

fn sink_writer(
    file: &IMFByteStream,
    manager: &IMFDXGIDeviceManager,
) -> windows::core::Result<IMFSinkWriter> {
    let options = attributes(4)?;
    // SAFETY: each key gets the type it documents; everything outlives the calls. Without a URL, the container
    // comes from the attributes.
    unsafe {
        options.SetGUID(
            &MF_TRANSCODE_CONTAINERTYPE,
            &MFTranscodeContainerType_FMPEG4,
        )?;
        options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        options.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, manager)?;
        // Throttling would block the thread. The pool of pictures already limits what is in flight.
        options.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        MFCreateSinkWriterFromURL(PCWSTR::null(), file, &options)
    }
}

fn add_video(writer: &IMFSinkWriter, video: &VideoFormat) -> windows::core::Result<u32> {
    // SAFETY: a live writer and types that outlive the calls.
    unsafe {
        let stream = writer.AddStream(&video.encoded()?)?;
        let input = video.converted()?;
        // An encoder that rejects some setting still works with its own.
        let tuned = encoding(video)
            .and_then(|settings| writer.SetInputMediaType(stream, &input, &settings));
        if tuned.is_err() {
            writer.SetInputMediaType(stream, &input, None)?;
        }
        Ok(stream)
    }
}

/// The Mac's settings: average rate of the preset, a key frame every two seconds and no reordered frames.
fn encoding(video: &VideoFormat) -> windows::core::Result<IMFAttributes> {
    let settings = attributes(5)?;
    let mean = video.bits_per_second;
    // SAFETY: a live object; every key takes a UINT32.
    unsafe {
        settings.SetUINT32(
            &CODECAPI_AVEncCommonRateControlMode,
            eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32,
        )?;
        settings.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, mean)?;
        settings.SetUINT32(
            &CODECAPI_AVEncCommonMaxBitRate,
            mean.saturating_add(mean / 2),
        )?;
        settings.SetUINT32(&CODECAPI_AVEncMPVGOPSize, video.frames_per_second * 2)?;
        settings.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
    }
    Ok(settings)
}

fn add_audio(writer: &IMFSinkWriter) -> windows::core::Result<u32> {
    // SAFETY: a live writer and types that outlive the calls.
    unsafe {
        let stream = writer.AddStream(&aac()?)?;
        writer.SetInputMediaType(stream, &pcm()?, None)?;
        Ok(stream)
    }
}

/// Whether the encoder the writer chose is a hardware one. When it cannot be known, the search in
/// [`has_hardware_encoder`] is good enough.
fn uses_hardware(writer: &IMFSinkWriter, stream: u32) -> bool {
    let Ok(writer) = writer.cast::<IMFSinkWriterEx>() else {
        return true;
    };
    for index in 0.. {
        let (mut category, mut transform) = (GUID::zeroed(), None);
        // SAFETY: the outputs outlive the call. Past the last transform it fails, which ends the loop.
        let found = unsafe {
            writer.GetTransformForStream(stream, index, Some(&mut category), &mut transform)
        };
        let (Ok(()), Some(transform)) = (found, transform) else {
            break;
        };
        if category == MFT_CATEGORY_VIDEO_ENCODER {
            // SAFETY: a live transform; a missing attribute is an error, not a value.
            return unsafe {
                transform.GetAttributes().is_ok_and(|attributes| {
                    attributes.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0
                        || attributes
                            .GetStringLength(&MFT_ENUM_HARDWARE_URL_Attribute)
                            .is_ok()
                })
            };
        }
    }
    true
}

fn key_control(writer: &IMFSinkWriter, stream: u32) -> Option<ICodecAPI> {
    let mut control = null_mut();
    // SAFETY: on success `control` is a new reference to the interface asked, which `from_raw` takes.
    unsafe {
        writer
            .GetServiceForStream(stream, &GUID::zeroed(), &ICodecAPI::IID, &mut control)
            .ok()?;
        (!control.is_null()).then(|| ICodecAPI::from_raw(control))
    }
}

/// The NV12 textures the pictures live in. They come back on their own when the encoder releases them.
struct Pictures {
    allocator: IMFVideoSampleAllocatorEx,
}

impl Pictures {
    fn new(manager: &IMFDXGIDeviceManager, video: &VideoFormat) -> windows::core::Result<Self> {
        // Some drivers do not make NV12 textures marked for the encoder; the encoder then copies them.
        Self::with_flags(
            manager,
            video,
            D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0,
        )
        .or_else(|_| Self::with_flags(manager, video, D3D11_BIND_RENDER_TARGET.0))
    }

    fn with_flags(
        manager: &IMFDXGIDeviceManager,
        video: &VideoFormat,
        flags: i32,
    ) -> windows::core::Result<Self> {
        let options = attributes(2)?;
        let mut raw = null_mut();
        // SAFETY: on success `raw` is a new reference to the interface asked, which `from_raw` takes; each key
        // gets the type it documents and everything outlives the calls.
        unsafe {
            options.SetUINT32(&MF_SA_D3D11_BINDFLAGS, flags as u32)?;
            options.SetUINT32(&MF_SA_D3D11_USAGE, D3D11_USAGE_DEFAULT.0 as u32)?;
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut raw)?;
            let allocator = IMFVideoSampleAllocatorEx::from_raw(raw);
            allocator.SetDirectXManager(manager)?;
            allocator.InitializeSampleAllocatorEx(2, PICTURES, &options, &video.converted()?)?;
            Ok(Self { allocator })
        }
    }

    /// A free picture, or `None` when none comes back in time.
    fn take(&self) -> windows::core::Result<Option<(IMFSample, Picture)>> {
        let deadline = std::time::Instant::now() + BUSY;
        loop {
            // SAFETY: a live allocator, already initialized.
            match unsafe { self.allocator.AllocateSample() } {
                Ok(sample) => {
                    let picture = picture_of(&sample)?;
                    fill_length(&sample)?;
                    return Ok(Some((sample, picture)));
                }
                Err(error) if error.code() != MF_E_SAMPLEALLOCATOR_EMPTY => return Err(error),
                Err(_) if std::time::Instant::now() >= deadline => return Ok(None),
                Err(_) => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        // SAFETY: a live allocator, not used again. Samples still out keep their own textures.
        let _ = unsafe { self.allocator.UninitializeSampleAllocator() };
    }
}

fn picture_of(sample: &IMFSample) -> windows::core::Result<Picture> {
    let mut raw = null_mut();
    // SAFETY: the samples of the allocator have one buffer over a texture of Direct3D 11; `raw` is a new
    // reference to it, which `from_raw` takes.
    unsafe {
        let buffer: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
        buffer.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
        let texture = ID3D11Texture2D::from_raw(raw);
        let slice = buffer.GetSubresourceIndex()?;
        debug_assert!(slice < describe(&texture).ArraySize);
        Ok(Picture { texture, slice })
    }
}

/// A buffer over a texture starts as empty, and the writer does not take empty samples.
fn fill_length(sample: &IMFSample) -> windows::core::Result<()> {
    // SAFETY: a live sample with one buffer.
    unsafe {
        let buffer = sample.GetBufferByIndex(0)?;
        let length = buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?;
        buffer.SetCurrentLength(length)
    }
}
