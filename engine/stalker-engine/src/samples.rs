//! Samples (`docs/windows-engine-api.md` §5.4): the ones of the library, in its `Samples` folder. Playing them is of
//! the interface. They have nothing in the state.
//!
//! Reading, cutting and copying a file goes one at a time in a thread of its own, which is also where Media
//! Foundation runs; the one that asks waits for it.

use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::params::Params;
use serde::Deserialize;
use serde_json::{Value, json};
use stalker_capture::decode;
use stalker_session::{Result, Timestamp};
use stalker_suite::Trash;
use stalker_suite::samples::{
    Added, AudioDecoder, Cut, Mode, NewSample, Probe, SampleChange, SampleEntry, SampleLibrary,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const METHODS: &[&str] = &[
    "samples_list",
    "sample_add",
    "sample_update",
    "sample_remove",
];

/// The file is too long to keep whole; `duration_s` says how long it is, and the person chooses a part.
const NEEDS_CUT: &str = "needs_cut";
/// Samples of sound handed over at a time.
const CHUNK: usize = 64 * 1024;

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    let library = engine.sample_library();
    match method {
        "samples_list" => engine.with_samples(move || {
            let index = library.load()?;
            let samples: Vec<Value> = index
                .samples
                .iter()
                .map(|entry| entry_json(&library, entry))
                .collect();
            Ok(json!({"samples": samples, "folder": library.folder()}))
        }),
        "sample_add" => {
            let source = PathBuf::from(params.text("path")?);
            if !source.is_absolute() {
                return Err(Failure::invalid(
                    "El archivo tiene que ser una ruta completa.",
                ));
            }
            let cut = match (
                number(params, "cut_start_s")?,
                number(params, "cut_duration_s")?,
            ) {
                (None, None) => None,
                (start_s, Some(duration_s)) => Some(Cut {
                    start_s: start_s.unwrap_or(0.0),
                    duration_s,
                }),
                (Some(_), None) => return Err(Failure::invalid("Falta cut_duration_s.")),
            };
            engine.with_samples(move || add(&library, &source, cut))
        }
        "sample_update" => {
            let id = params.text("id")?.to_owned();
            let change = change(params)?;
            engine.with_samples(move || {
                let entry = library.update(&id, change)?;
                Ok(json!({"sample": entry_json(&library, &entry)}))
            })
        }
        "sample_remove" => {
            let id = params.text("id")?.to_owned();
            let trash = Trash::for_paths(&engine.paths);
            engine.with_samples(move || Ok(library.remove(&id, &trash).map(|()| json!({}))?))
        }
        _ => Err(crate::dispatch::unknown(method)),
    }
}

impl Engine {
    /// Of the folder where new sessions go, as it is now.
    fn sample_library(&self) -> SampleLibrary {
        let folder = self
            .shared
            .read(|state| state.library.output_directory.clone());
        SampleLibrary::new(Path::new(&folder))
    }

    fn with_samples(&self, work: impl FnOnce() -> Answer + Send + 'static) -> Answer {
        self.samples.ask(work).unwrap_or_else(|| {
            Err(Failure::new(
                code::INTERNAL,
                "No se pudo trabajar con los samples.",
            ))
        })
    }
}

fn add(library: &SampleLibrary, source: &Path, cut: Option<Cut>) -> Answer {
    let new = NewSample {
        cut,
        ..NewSample::default()
    };
    let (entry, is_duplicate) = match library.add(source, new, &MediaDecoder, Timestamp::now())? {
        Added::Added(entry) => (entry, false),
        Added::Duplicate(entry) => (entry, true),
        Added::NeedsCut { duration_s } => {
            return Err(Failure::new(
                NEEDS_CUT,
                "El archivo dura más de 30 s: elige qué parte guardar.",
            )
            .with("duration_s", duration_s));
        }
    };
    // With `duplicate` nothing was copied: it is the one that was there.
    Ok(json!({"sample": entry_json(library, &entry), "duplicate": is_duplicate}))
}

fn change(params: &Params) -> Answer<SampleChange> {
    let mode = params
        .get("mode")
        .map(|mode| {
            Mode::deserialize(mode)
                .map_err(|_| Failure::invalid("mode tiene que ser one_shot, loop o hold."))
        })
        .transpose()?;
    Ok(SampleChange {
        name: params.optional_text("name")?.map(str::to_owned),
        mode,
        gain_db: number(params, "gain_db")?,
        tags: None,
        // An explicit null takes the color away; without the key it stays.
        color: match params.map().contains_key("color") {
            true => Some(params.optional_text("color")?.map(str::to_owned)),
            false => None,
        },
    })
}

fn number(params: &Params, name: &str) -> Answer<Option<f64>> {
    params
        .get(name)
        .map(|value| {
            value
                .as_f64()
                .ok_or_else(|| Failure::invalid(format!("{name} tiene que ser un número.")))
        })
        .transpose()
}

fn entry_json(library: &SampleLibrary, entry: &SampleEntry) -> Value {
    // The stretch that was kept of a longer file.
    let cut = entry.origin.as_ref().and_then(|origin| {
        let path = Path::new(origin.path.as_deref()?);
        Some(json!({
            "file": path.file_name()?.to_string_lossy(),
            "start_s": origin.start?,
            "duration_s": origin.duration?,
        }))
    });
    json!({
        "id": entry.id,
        "name": entry.name,
        "file": entry.file,
        "path": library.path(entry),
        "seconds": entry.duration,
        "channels": entry.channels,
        "sample_rate": entry.sample_rate,
        "cut": cut,
        "mode": entry.mode,
        "gain_db": entry.gain,
        "color": entry.color,
        "missing": !library.is_present(entry),
    })
}

/// What Windows reads by itself: M4A, and the WAV that `stalker-suite` does not.
struct MediaDecoder;

impl AudioDecoder for MediaDecoder {
    fn probe(&self, path: &Path) -> Result<Probe> {
        let info = decode::probe(path)?;
        Ok(Probe {
            duration_s: info.duration_s,
            channels: info.channels,
            sample_rate: f64::from(info.sample_rate),
        })
    }

    fn decode(
        &self,
        path: &Path,
        cut: Cut,
        sink: &mut dyn FnMut(&[f32]) -> Result<()>,
    ) -> Result<()> {
        let sound = decode::decode(path, cut.start_s, cut.duration_s)?;
        // Whole frames.
        let channels = usize::from(sound.format.channels).max(1);
        sound
            .samples
            .chunks(CHUNK / channels * channels)
            .try_for_each(sink)
    }
}
