//! devyat in the nu9ve suite, on Windows: its folders, the recording signal, the actions, the notes and what
//! assistants do with them, the samples, the controller and the suite's lights, the records other apps find it by,
//! and its settings with their sounds and notices.
//!
//! The rules are those of `apps/mac/Sources/DevyatCore`; the formats, the suite's contracts
//! (`vendor/nu9ve-core/contracts`). No window, microphone nor sound is opened here: what needs the system comes as
//! a parameter ([`notes::Encode`], [`samples::AudioDecoder`]). Texts for the person are in Spanish.

pub mod actions;
pub mod agent_changes;
pub mod controller;
mod files;
pub mod installed;
pub mod lights;
pub mod mcp;
pub mod midi;
pub mod notes;
pub mod notices;
pub mod nuun;
pub mod paths;
pub mod router;
pub mod samples;
pub mod settings;
pub mod signal;
pub mod sounds;
pub mod speech;
mod text;
mod trash;
mod wall_time;

pub use agent_changes::{AgentChanges, Change, ChangeKind};
pub use devyat_session::{Error, Result};
pub use mcp::{NotesEngine, Reply};
pub use notes::VoiceNotes;
pub use paths::Paths;
pub use samples::SampleLibrary;
pub use settings::Settings;
pub use signal::SignalPublisher;
pub use trash::Trash;
pub use wall_time::WallTime;

use devyat_session::json;
