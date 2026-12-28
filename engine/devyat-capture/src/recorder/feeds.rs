//! Where each capture goes: to its files, and to whoever else listens. All of it runs on the threads of the
//! captures, so nothing here waits.

use super::reporter::{Gate, Reporter};
use crate::Error;
use crate::audio::note::NoteFeed;
use crate::audio::source::SourceWriter;
use crate::audio::{AudioBuffer, AudioEvent, AudioSink};
use crate::clicks::ClickView;
use crate::clock::Epoch;
use crate::geometry::PixelRect;
use crate::input::ScreenTracker;
use crate::screen::{CapturedFrame, ScreenSink};
use crate::video::ScreenWriter;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

/// One screen, to its movie.
pub(super) struct ScreenFeed {
    pub track: String,
    pub writer: Arc<ScreenWriter>,
    pub reporter: Arc<Reporter>,
    pub gate: Arc<Gate>,
    pub clicks: Option<ClickView>,
    /// Where the input log learns that a window moved. It starts after the captures.
    pub tracker: Arc<OnceLock<ScreenTracker>>,
    pub is_window: bool,
}

impl ScreenSink for ScreenFeed {
    fn frame(&self, frame: CapturedFrame) {
        if frame.ticks() <= self.gate.end() {
            self.writer.write_frame(frame);
        }
    }

    fn moved(&self, bounds: PixelRect) {
        if let Some(clicks) = &self.clicks {
            clicks.moved(bounds);
        }
        // The log has the displays where they were when it began, as on the Mac.
        if self.is_window
            && let Some(tracker) = self.tracker.get()
        {
            tracker.moved(&self.track, bounds);
        }
    }

    fn ended(&self, error: Error) {
        self.reporter.fail(error);
    }
}

/// What the computer plays, to `sources/system.wav` and to the sound of `screen.mp4`.
pub(super) struct SystemFeed {
    pub source: Arc<SourceWriter>,
    pub movie: Arc<ScreenWriter>,
    pub epoch: Epoch,
    pub reporter: Arc<Reporter>,
    pub gate: Arc<Gate>,
}

impl AudioSink for SystemFeed {
    fn buffer(&self, buffer: AudioBuffer<'_>) {
        self.source.write(buffer);
        let buffer = buffer.until(self.gate.end());
        if buffer.ticks >= self.epoch.ticks() {
            self.movie
                .write_audio(buffer.samples, buffer.movie_position(self.epoch));
        }
        if self.source.has_received() {
            self.reporter.system_received();
        }
    }

    fn event(&self, event: AudioEvent) {
        self.source.event(event);
    }

    fn ended(&self, error: Error) {
        self.source.ended(error);
    }
}

/// The voice note that takes the microphone of the session, if there is one now.
#[derive(Default)]
pub(super) struct NoteSlot(Mutex<Option<NoteFeed>>);

impl NoteSlot {
    /// The last note asked for is the one that hears.
    pub fn set(&self, feed: NoteFeed) {
        *self.lock() = Some(feed);
    }

    fn with(&self, use_feed: impl FnOnce(&NoteFeed)) {
        let mut slot = self.lock();
        // One that finished gives its place back.
        let _ = slot.take_if(|feed| !feed.is_open());
        if let Some(feed) = slot.as_ref() {
            use_feed(feed);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<NoteFeed>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The microphone, to `sources/mic.wav` and to the note.
pub(super) struct MicrophoneFeed {
    pub source: Arc<SourceWriter>,
    pub note: Arc<NoteSlot>,
    pub reporter: Arc<Reporter>,
}

impl AudioSink for MicrophoneFeed {
    fn buffer(&self, buffer: AudioBuffer<'_>) {
        self.source.write(buffer);
        self.note.with(|note| note.buffer(buffer));
        if self.source.has_received() {
            self.reporter.microphone_received();
        }
    }

    fn event(&self, event: AudioEvent) {
        self.note.with(|note| note.event(&event));
        self.source.event(event);
    }

    fn ended(&self, error: Error) {
        self.note.with(|note| note.ended(error.clone()));
        self.source.ended(error);
    }
}
