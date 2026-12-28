//! Sound out, for the test and the live listening of Configuración.

use super::AudioFormat;
use super::devices;
use super::format::float;
use super::worker::{Control, Event, Worker, wait};
use crate::Result;
use crate::clock::TICKS_PER_SECOND;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient,
    IAudioRenderClient,
};
use windows::Win32::System::Com::CLSCTX_ALL;

/// What the output keeps ahead: 60 ms.
const BUFFER: i64 = 6 * TICKS_PER_SECOND / 100;
/// The longest that live sound waits to be heard. Past that it is dropped instead of being heard later and later.
const LIVE: i64 = TICKS_PER_SECOND / 5;
/// What the device still has to play after its buffer is empty, in milliseconds.
const TAIL: u32 = 100;

/// Sound on the system's output, which it converts to whatever it has. Dropping it stops at once.
pub(super) struct Playback {
    format: AudioFormat,
    shared: Arc<Shared>,
    _worker: Worker,
}

struct Shared {
    waiting: Mutex<VecDeque<f32>>,
    /// Nothing else comes after what waits.
    is_whole: bool,
    is_over: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, VecDeque<f32>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Playback {
    /// Plays all of `samples`. [`Self::is_over`] tells when.
    pub fn of(format: AudioFormat, samples: Vec<f32>) -> Result<Self> {
        Self::start(format, samples.into(), true)
    }

    /// Plays what [`Self::push`] brings.
    pub fn live(format: AudioFormat) -> Result<Self> {
        Self::start(format, VecDeque::new(), false)
    }

    /// It does not wait for the output, which its thread opens.
    fn start(format: AudioFormat, waiting: VecDeque<f32>, is_whole: bool) -> Result<Self> {
        let shared = Arc::new(Shared {
            waiting: Mutex::new(waiting),
            is_whole,
            is_over: AtomicBool::new(false),
        });
        let player = Arc::clone(&shared);
        let worker = Worker::start("stalker-playback", move |control| {
            // Without an output there is nothing to hear, and nothing else depends on it.
            let _ = play(format, &player, control);
            player.is_over.store(true, Ordering::Release);
        })?;
        Ok(Self {
            format,
            shared,
            _worker: worker,
        })
    }

    pub fn format(&self) -> AudioFormat {
        self.format
    }

    /// Everything sounded, or the output is gone.
    pub fn is_over(&self) -> bool {
        self.shared.is_over.load(Ordering::Acquire)
    }

    /// Adds live sound, unless too much waits already.
    pub fn push(&self, samples: &[f32]) {
        let mut waiting = self.shared.lock();
        let ahead = self.format.duration(self.format.frames(waiting.len()));
        if ahead <= LIVE {
            waiting.extend(samples);
        }
    }
}

fn play(format: AudioFormat, shared: &Shared, control: &Control) -> windows::core::Result<()> {
    let Some(output) = Output::open(format)? else {
        return Ok(());
    };
    while !control.is_stopped() {
        let is_empty = output.fill(&mut shared.lock())?;
        if is_empty && shared.is_whole {
            wait(&[control.wake.raw()], TAIL);
            break;
        }
        wait(&[control.wake.raw(), output.ready.raw()], TAIL);
    }
    Ok(())
}

struct Output {
    client: IAudioClient,
    render: IAudioRenderClient,
    ready: Event,
    /// Frames that fit.
    size: u32,
    channels: usize,
}

impl Output {
    /// The system's output, already playing. `None` without one.
    fn open(format: AudioFormat) -> windows::core::Result<Option<Self>> {
        let Ok(enumerator) = devices::enumerator() else {
            return Ok(None);
        };
        let Some(device) = devices::default_output(&enumerator)? else {
            return Ok(None);
        };
        let ready = Event::new()?;
        // SAFETY: live objects; the format outlives the call that reads it, and the event the stream.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                BUFFER,
                0,
                &float(format),
                None,
            )?;
            client.SetEventHandle(ready.raw())?;
            let size = client.GetBufferSize()?;
            let render = client.GetService()?;
            client.Start()?;
            Ok(Some(Self {
                client,
                render,
                ready,
                size,
                channels: usize::from(format.channels.max(1)),
            }))
        }
    }

    /// Hands over what fits. True when there is nothing left, neither waiting nor in the device.
    fn fill(&self, waiting: &mut VecDeque<f32>) -> windows::core::Result<bool> {
        // SAFETY: a live client, called from its only thread.
        let queued = unsafe { self.client.GetCurrentPadding() }?;
        let free = self.size.saturating_sub(queued) as usize;
        let frames = (waiting.len() / self.channels).min(free);
        if frames == 0 {
            return Ok(queued == 0 && waiting.len() < self.channels);
        }
        // SAFETY: Windows lends room for that many frames until `ReleaseBuffer`, and only they are written.
        unsafe {
            let room = self.render.GetBuffer(frames as u32)?.cast::<f32>();
            for (index, sample) in waiting.drain(..frames * self.channels).enumerate() {
                room.add(index).write_unaligned(sample);
            }
            self.render.ReleaseBuffer(frames as u32, 0)?;
        }
        Ok(false)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: a live client. It fails only when its device is gone.
        let _ = unsafe { self.client.Stop() };
    }
}
