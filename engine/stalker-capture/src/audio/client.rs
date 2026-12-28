//! A stream of WASAPI that captures: an input, what an output plays, or what a tree of processes plays.

use super::AudioFormat;
use super::com_object::completion;
use super::format::{Layout, float};
use super::worker::{Event, wait};
use crate::clock::{self, TICKS_PER_SECOND};
use std::mem::ManuallyDrop;
use std::ptr::null_mut;
use std::sync::Arc;
use windows::Win32::Foundation::{E_ACCESSDENIED, ERROR_TIMEOUT, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT,
    AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR, AUDCLNT_E_UNSUPPORTED_FORMAT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_NOPERSIST,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDCLNT_STREAMOPTIONS_RAW,
    AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
    ActivateAudioInterfaceAsync, AudioCategory_Other, AudioClientProperties, IAudioCaptureClient,
    IAudioClient, IAudioClient2, IMMDevice, PROCESS_LOOPBACK_MODE,
    VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{BLOB, CLSCTX_ALL, CoTaskMemFree};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{Error, HRESULT, IUnknown, Interface, Result};

/// Sound that Windows keeps when the thread is late: half a second.
const BUFFER: i64 = TICKS_PER_SECOND / 2;
/// The longest that Windows is waited for to open a tree of processes, in milliseconds.
const ACTIVATION: u32 = 5_000;
/// [`AudioFormat::SYSTEM`], whatever the output has.
const CONVERTED: u32 = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

/// What a stream delivers each time.
pub(super) struct Packet<'a> {
    pub samples: &'a [f32],
    pub ticks: i64,
    pub is_discontinuous: bool,
}

/// It lives whole in the thread that opened it.
pub(super) struct Stream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    ready: Event,
    layout: Layout,
    stamps: Stamps,
    samples: Vec<f32>,
}

impl Stream {
    /// An input, with the rate and channels it has in Windows. Without the effects of the system or the driver
    /// when the device allows it, since the sources are never processed.
    pub fn microphone(device: &IMMDevice) -> Result<Self> {
        Self::input(device, true).or_else(|error| {
            if error.code() == E_ACCESSDENIED {
                Err(error)
            } else {
                Self::input(device, false)
            }
        })
    }

    fn input(device: &IMMDevice, is_raw: bool) -> Result<Self> {
        // SAFETY: a live device; the properties outlive the call that reads them, which goes before the format.
        let (client, format) = unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            if is_raw {
                let properties = AudioClientProperties {
                    cbSize: size_of::<AudioClientProperties>() as u32,
                    bIsOffload: false.into(),
                    eCategory: AudioCategory_Other,
                    Options: AUDCLNT_STREAMOPTIONS_RAW,
                };
                client
                    .cast::<IAudioClient2>()?
                    .SetClientProperties(&properties)?;
            }
            let format = MixFormat(client.GetMixFormat()?);
            (client, format)
        };
        // SAFETY: Windows gives a whole description, alive until `format` is dropped.
        let layout = unsafe { Layout::read(format.0) }
            .ok_or_else(|| Error::from_hresult(AUDCLNT_E_UNSUPPORTED_FORMAT))?;
        Self::open(client, AUDCLNT_STREAMFLAGS_NOPERSIST, format.0, layout)
    }

    /// Everything that an output plays, Stalker included. While nothing plays it delivers nothing.
    pub fn output(device: &IMMDevice) -> Result<Self> {
        // SAFETY: a live device.
        let client = unsafe { device.Activate(CLSCTX_ALL, None) }?;
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | CONVERTED;
        Self::open(client, flags, &float(AudioFormat::SYSTEM), Layout::SYSTEM)
    }

    /// What a process and those it started play, or everything but them, on any output.
    pub fn process(process: u32, mode: PROCESS_LOOPBACK_MODE) -> Result<Self> {
        let open = |flags| {
            let client = activate(process, mode)?;
            Self::open(client, flags, &float(AudioFormat::SYSTEM), Layout::SYSTEM)
        };
        // Some versions of Windows refuse the conversion here, where it is not needed.
        open(AUDCLNT_STREAMFLAGS_LOOPBACK | CONVERTED)
            .or_else(|_| open(AUDCLNT_STREAMFLAGS_LOOPBACK))
    }

    fn open(
        client: IAudioClient,
        flags: u32,
        format: *const WAVEFORMATEX,
        layout: Layout,
    ) -> Result<Self> {
        let ready = Event::new()?;
        // SAFETY: the callers give a live client that was never initialized and a description that outlives the
        // call. The event lives as long as the stream.
        let capture = unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                flags | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                BUFFER,
                0,
                format,
                None,
            )?;
            client.SetEventHandle(ready.raw())?;
            let capture = client.GetService()?;
            client.Start()?;
            capture
        };
        Ok(Self {
            client,
            capture,
            ready,
            layout,
            stamps: Stamps::default(),
            samples: Vec::new(),
        })
    }

    pub fn format(&self) -> AudioFormat {
        self.layout.format
    }

    /// Set each time there is something to read.
    pub fn ready(&self) -> HANDLE {
        self.ready.raw()
    }

    /// Hands over everything that has arrived. After an error the stream is of no more use.
    pub fn read(&mut self, mut deliver: impl FnMut(Packet<'_>)) -> Result<()> {
        let flag = |flags: u32, name: i32| flags & name as u32 != 0;
        // SAFETY: a live client, called from its only thread.
        while unsafe { self.capture.GetNextPacketSize() }? > 0 {
            let (mut data, mut frames, mut flags, mut position) = (null_mut(), 0, 0, 0);
            // SAFETY: as above; the outputs outlive the call.
            unsafe {
                self.capture.GetBuffer(
                    &mut data,
                    &mut frames,
                    &mut flags,
                    None,
                    Some(&mut position),
                )
            }?;
            self.samples.clear();
            let format = self.layout.format;
            if flag(flags, AUDCLNT_BUFFERFLAGS_SILENT.0) || data.is_null() {
                let samples = frames as usize * usize::from(format.channels);
                self.samples.resize(samples, 0.0);
            } else {
                let bytes = frames as usize * self.layout.frame_bytes();
                // SAFETY: Windows lends that many bytes until `ReleaseBuffer`.
                let bytes = unsafe { std::slice::from_raw_parts(data, bytes) };
                self.layout.decode(bytes, &mut self.samples);
            }
            // SAFETY: gives back what `GetBuffer` lent, which is not used any more.
            unsafe { self.capture.ReleaseBuffer(frames) }?;
            if frames == 0 {
                break;
            }
            let has_time = !flag(flags, AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0);
            let ticks = self.stamps.place(
                has_time.then_some(position as i64),
                clock::now(),
                format.duration(frames as usize),
            );
            deliver(Packet {
                samples: &self.samples,
                ticks,
                is_discontinuous: flag(flags, AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0),
            });
        }
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: a live client. It fails only when its device is gone.
        let _ = unsafe { self.client.Stop() };
    }
}

/// The format of the system's mixer, which the caller has to free.
struct MixFormat(*mut WAVEFORMATEX);

impl Drop for MixFormat {
    fn drop(&mut self) {
        // SAFETY: it came from `GetMixFormat`, in COM's memory, and is not used again.
        unsafe { CoTaskMemFree(Some(self.0.cast_const().cast())) };
    }
}

/// Opens the virtual device that plays what a tree of processes does (Windows 10 2004 and later).
fn activate(process: u32, mode: PROCESS_LOOPBACK_MODE) -> Result<IAudioClient> {
    // On the heap and freed by hand: a call that never ends could still read it.
    let parameters = Box::into_raw(Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: mode,
            },
        },
    }));
    // Never dropped: that would free `parameters` as if it were COM's memory.
    let variant = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: parameters.cast(),
                    },
                },
            }),
        },
    });
    let done = Arc::new(Event::new()?);
    let handler = completion(Arc::clone(&done));
    // SAFETY: a constant name, and parameters that outlive the activation; the handler counts its references.
    let operation = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &handler,
        )
    };
    let is_done = operation.is_err() || wait(&[done.raw()], ACTIVATION);
    if is_done {
        // SAFETY: made by `Box::into_raw` above; the activation ended or never started.
        drop(unsafe { Box::from_raw(parameters) });
    }
    let operation = operation?;
    if !is_done {
        return Err(Error::from_hresult(ERROR_TIMEOUT.to_hresult()));
    }
    let (mut result, mut client) = (HRESULT(0), None::<IUnknown>);
    // SAFETY: an activation that ended; the outputs outlive the call.
    unsafe { operation.GetActivateResult(&mut result, &mut client) }?;
    result.ok()?;
    client.ok_or_else(Error::empty)?.cast()
}

/// Gives each buffer its time. What the device says is taken when it makes sense.
#[derive(Debug, Default)]
struct Stamps {
    /// Start and end of the last buffer.
    last: Option<(i64, i64)>,
}

impl Stamps {
    /// A time that is further than this from now is not one.
    const PLAUSIBLE: i64 = 10 * TICKS_PER_SECOND;
    /// Without a time from the device, a buffer that arrives this close to the end of the last one follows it.
    const JITTER: i64 = TICKS_PER_SECOND / 10;

    fn place(&mut self, reported: Option<i64>, now: i64, duration: i64) -> i64 {
        let reported = reported.filter(|ticks| (now - ticks).abs() <= Self::PLAUSIBLE);
        let ticks = reported.unwrap_or_else(|| {
            let arrived = now - duration;
            self.last
                .map(|(_, end)| end)
                .filter(|end| (arrived - end).abs() <= Self::JITTER)
                .unwrap_or(arrived)
        });
        // Time never goes back: a track whose buffers do is closed.
        let ticks = match self.last {
            Some((start, end)) if ticks <= start => end.max(start + 1),
            _ => ticks,
        };
        self.last = Some((ticks, ticks + duration));
        ticks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: i64 = TICKS_PER_SECOND / 100;
    const NOW: i64 = 500 * TICKS_PER_SECOND;

    #[test]
    fn the_time_of_the_device_is_taken_as_it_is() {
        let mut stamps = Stamps::default();
        assert_eq!(stamps.place(Some(NOW - 7), NOW, BLOCK), NOW - 7);
        let next = NOW + BLOCK + 40;
        assert_eq!(stamps.place(Some(next), next, BLOCK), next);
    }

    #[test]
    fn without_a_time_buffers_follow_each_other() {
        let mut stamps = Stamps::default();
        let first = stamps.place(None, NOW, BLOCK);
        assert_eq!(first, NOW - BLOCK);
        // It arrived 30 ms late, and still follows.
        assert_eq!(stamps.place(Some(0), NOW + 4 * BLOCK, BLOCK), NOW);
        // After a pause it goes where it arrived.
        let later = NOW + 200 * BLOCK;
        assert_eq!(stamps.place(None, later, BLOCK), later - BLOCK);
    }

    #[test]
    fn time_never_goes_back() {
        let mut stamps = Stamps::default();
        stamps.place(Some(NOW), NOW, BLOCK);
        assert_eq!(stamps.place(Some(NOW), NOW, BLOCK), NOW + BLOCK);
        assert_eq!(stamps.place(Some(NOW - BLOCK), NOW, BLOCK), NOW + 2 * BLOCK);
    }
}
