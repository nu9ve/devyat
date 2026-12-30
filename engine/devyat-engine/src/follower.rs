//! Who follows a recording without being part of it: the voice notes, which take its microphone, and the controller,
//! whose raw MIDI goes into it (`docs/windows-engine-api.md` §5.4 and §5.5).
//!
//! What a follower writes goes through [`crate::app::Engine::log_scene`] and [`crate::app::Engine::log_midi`]. To
//! know of any other change, such as the phase or the preset, it waits on the state like everyone.

use crate::app::Engine;
use crate::devices::Session;
use std::sync::Arc;

/// Its calls come one after the other, on the thread of the recording and with nothing locked. None can stop it.
pub trait Follower: Send + Sync {
    /// The session records already.
    fn started(&self, _engine: &Arc<Engine>, _session: &Arc<dyn Session>) {}

    /// It has its last sample and is about to close: a note with its microphone opens its own meanwhile.
    fn ending(&self, _engine: &Arc<Engine>, _session: &Arc<dyn Session>) {}

    /// It is closed, well or not, and the microphone is free.
    fn ended(&self, _engine: &Arc<Engine>) {}
}
