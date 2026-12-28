//! `record`: a session without an interface.

use super::arguments::RecordOptions;
use super::{FAILED, Outcome};
use crate::signal::wall_clock;
use stalker_capture::console;
use stalker_capture::recorder::{FinishedSession, Recorder, RecorderEvent, RecorderOptions};
use stalker_session::{
    Error, Platform, PresetLibrary, PresetStore, RecordingPreset, Result, SessionStatus, Uuid, code,
};
use stalker_suite::signal::qpc_epoch;
use stalker_suite::{Paths, SignalPublisher, WallTime};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// How long Ctrl+C may wait.
const BEAT: Duration = Duration::from_millis(100);

/// Records until the time is up, Ctrl+C, or a failure, and saves.
pub(super) fn run(options: &RecordOptions) -> Result<Outcome> {
    let paths = Paths::current()?;
    let library = PresetStore::new(paths.presets()).load(
        &paths.default_library.to_string_lossy(),
        &[],
        Platform::Windows,
    )?;
    let preset = chosen(&library, options.preset.as_deref())?.clone();
    let folder = match &options.output {
        Some(folder) => std::path::absolute(folder).map_err(|error| {
            Error::new(
                code::STORAGE,
                format!("No se entiende la carpeta {}: {error}", folder.display()),
            )
        })?,
        None => PathBuf::from(&library.output_directory),
    };

    // Before anything records, so Ctrl+C never loses it.
    console::catch_interrupt()?;
    let (sender, events) = channel();
    let session_id = Uuid::random()?;
    let captures = preset.signal_captures();
    let mut signal = Signal::open(&paths);
    signal.say(|publisher| publisher.preparing(&session_id, &captures));
    // However it ends, the signal is withdrawn when it goes.
    let recorder = Recorder::start(
        RecorderOptions {
            preset,
            library: folder,
            session_id: session_id.clone(),
            project: None,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            own_hotkeys: Vec::new(),
        },
        Arc::new(move |event| {
            let _ = sender.send(event);
        }),
    )?;
    signal.say(|publisher| {
        let epoch = recorder.epoch();
        publisher.recording(
            &session_id,
            qpc_epoch(epoch.ticks()),
            wall_clock(epoch),
            recorder.captures(),
        )
    });
    eprintln!(
        "Grabando en {}. Ctrl+C detiene y guarda.",
        recorder.folder().display()
    );
    wait(&events, options.time);
    signal.say(|publisher| publisher.finalizing(WallTime::now()));
    let done = recorder.stop(None);
    signal.say(SignalPublisher::idle);
    done.map(|done| told(&done))
}

/// The recording signal of the suite. The app shares its file, which only has one while it records: whoever
/// starts first carries it.
struct Signal(SignalPublisher);

impl Signal {
    fn open(paths: &Paths) -> Self {
        Self(SignalPublisher::new(
            paths.suite.recording.clone(),
            env!("CARGO_PKG_VERSION"),
        ))
    }

    /// A failure is only told: it is a courtesy, and the recording goes on.
    fn say(&mut self, publish: impl FnOnce(&mut SignalPublisher) -> Result<()>) {
        if let Err(error) = publish(&mut self.0) {
            eprintln!("Aviso: señal de grabación: {}", error.message);
        }
    }
}

fn chosen<'a>(library: &'a PresetLibrary, name: Option<&str>) -> Result<&'a RecordingPreset> {
    let Some(name) = name else {
        return library.selected_preset().ok_or_else(|| {
            Error::new(code::INVALID_LIBRARY, "No hay un preset elegido en la app.")
        });
    };
    let named = |is_it: &dyn Fn(&str) -> bool| {
        library
            .presets
            .iter()
            .find(|preset| is_it(preset.name.as_str()))
    };
    named(&|found| found == name)
        .or_else(|| named(&|found| found.to_lowercase() == name.to_lowercase()))
        .ok_or_else(|| {
            let names: Vec<_> = library
                .presets
                .iter()
                .map(|preset| preset.name.as_str())
                .collect();
            Error::new(
                code::INVALID_PRESET,
                format!(
                    "No hay un preset «{name}». Los que hay: {}.",
                    names.join(", ")
                ),
            )
        })
}

/// Returns when it is time to stop. The issues are said as they come.
fn wait(events: &Receiver<RecorderEvent>, time: Option<Duration>) {
    let start = Instant::now();
    while !console::was_interrupted() && time.is_none_or(|time| start.elapsed() < time) {
        let left = time.map_or(BEAT, |time| time.saturating_sub(start.elapsed()));
        match events.recv_timeout(left.min(BEAT)) {
            Ok(RecorderEvent::Issue(issue)) => eprintln!("Aviso: {issue}"),
            Ok(RecorderEvent::Failed(_)) => return,
            Ok(RecorderEvent::MicrophoneReceived | RecorderEvent::SystemAudioReceived) | Err(_) => {
            }
        }
    }
}

/// An interrupted session is a failure even though it is saved: a script must know it.
fn told(done: &FinishedSession) -> Outcome {
    let is_whole = done.manifest.status == SessionStatus::Completed;
    let name = if is_whole {
        "Sesión guardada"
    } else {
        "Sesión interrumpida"
    };
    let problem = done.problem.as_ref();
    Outcome {
        text: format!("{name}: {}\n", done.folder.display()),
        errors: problem
            .map(|problem| format!("{problem}\n"))
            .unwrap_or_default(),
        code: if is_whole { 0 } else { FAILED },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> PresetLibrary {
        PresetLibrary::new("C:\\Videos", Platform::Windows).unwrap()
    }

    #[test]
    fn a_preset_is_found_by_its_name() {
        let library = library();
        assert_eq!(chosen(&library, None).unwrap().name, "Clean");
        assert_eq!(chosen(&library, Some("Tutorial")).unwrap().name, "Tutorial");
        assert_eq!(chosen(&library, Some("multicam")).unwrap().name, "Multicam");
        let error = chosen(&library, Some("Otro")).unwrap_err();
        assert_eq!(
            error.message,
            "No hay un preset «Otro». Los que hay: Clean, Multicam, Tutorial."
        );
    }

    #[test]
    fn the_signal_goes_with_the_recording_also_with_the_app_open() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().to_string_lossy().into_owned();
        let env = |key: &str| (key == stalker_suite::paths::QA_VARIABLE).then(|| folder.clone());
        let paths = Paths::new(&env, None).unwrap();
        let file = paths.suite.recording.as_ref().unwrap().join("stalker.json");
        let id = Uuid::random().unwrap();
        std::fs::create_dir_all(&paths.support).unwrap();
        let app = std::fs::File::create(paths.support.join(crate::server::LOCK)).unwrap();
        app.lock().unwrap();

        let mut signal = Signal::open(&paths);
        signal.say(|publisher| publisher.preparing(&id, &["screen"]));
        assert!(file.exists());
        drop(signal);
        assert!(!file.exists());
    }

    #[test]
    fn it_stops_when_the_time_is_up_or_something_failed() {
        let (sender, events) = channel();
        let start = Instant::now();
        wait(&events, Some(Duration::from_millis(30)));
        assert!(start.elapsed() >= Duration::from_millis(30));
        sender
            .send(RecorderEvent::Failed(Error::new("x", "Se cortó.")))
            .unwrap();
        // Without a time, only the failure ends it.
        wait(&events, None);
    }
}
