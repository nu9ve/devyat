//! Stalker's own samples (`stalker-samples/1`), after `SampleLibrary.swift`: `<library>\Samples\` with its
//! `samples.json`, which only Stalker writes. A file is always copied in, never referenced: whole up to
//! [`MAX_DURATION_S`], and as a cut when it is longer. Nothing is played here.

mod audio;
mod entry;
mod pcm;

pub use audio::{AudioDecoder, Probe};
pub use entry::{Mode, SampleEntry, SampleIndex, SampleOrigin};

use crate::{Trash, files, json};
use serde_json::Value;
use stalker_session::{Error, Result, Timestamp, naming};
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "Samples";
pub const INDEX: &str = "samples.json";
pub const MAX_DURATION_S: f64 = 30.0;
pub const MIN_DURATION_S: f64 = 0.1;
/// Durations closer than this are the same.
const TOLERANCE_S: f64 = 0.0005;
const MIN_GAIN_DB: f64 = -24.0;
const MAX_GAIN_DB: f64 = 12.0;

/// The `code` of the errors of this module; file failures use `stalker_session::code::STORAGE`.
pub mod code {
    pub const UNREADABLE: &str = "unreadable_audio";
    pub const UNSUPPORTED: &str = "unsupported_audio";
    pub const BAD_CUT: &str = "bad_cut";
    pub const NOT_FOUND: &str = "not_found";
    /// A value of [`super::SampleChange`] that cannot be.
    pub const INVALID_SAMPLE: &str = "invalid_sample";
    /// `samples.json` is damaged or of another contract. It stays as it is.
    pub const INVALID_INDEX: &str = "invalid_samples";
}

/// A stretch of a file, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub start_s: f64,
    pub duration_s: f64,
}

/// What to add, besides the file.
#[derive(Clone, Copy, Debug, Default)]
pub struct NewSample<'a> {
    /// The file's name without its extension, when there is none.
    pub name: Option<&'a str>,
    pub cut: Option<Cut>,
    /// The app that published it, and its id there.
    pub app: Option<&'a str>,
    pub app_id: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Added {
    Added(SampleEntry),
    /// The same audio is already in the library: nothing was copied.
    Duplicate(SampleEntry),
    /// It is over [`MAX_DURATION_S`]: nothing was copied, and the person chooses a cut.
    NeedsCut {
        duration_s: f64,
    },
}

/// What the person can change of a sample; `None` leaves it as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SampleChange {
    pub name: Option<String>,
    pub mode: Option<Mode>,
    pub gain_db: Option<f64>,
    pub tags: Option<Vec<String>>,
    /// One of the nine colors of a controller; `Some(None)` takes it away.
    pub color: Option<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleLibrary {
    folder: PathBuf,
}

impl SampleLibrary {
    /// In the library of the sessions.
    pub fn new(library: &Path) -> Self {
        Self {
            folder: library.join(FOLDER),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn index_path(&self) -> PathBuf {
        self.folder.join(INDEX)
    }

    /// The file of a sample. Always inside the folder, whatever the index says.
    pub fn path(&self, entry: &SampleEntry) -> PathBuf {
        self.folder.join(
            Path::new(&entry.file)
                .file_name()
                .unwrap_or(entry.id.as_ref()),
        )
    }

    /// False when the file was moved or deleted outside Stalker.
    pub fn is_present(&self, entry: &SampleEntry) -> bool {
        self.path(entry).is_file()
    }

    /// Without a file, an empty index. One that does not read is an error, and is never replaced.
    pub fn load(&self) -> Result<SampleIndex> {
        let path = self.index_path();
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(SampleIndex::default());
            }
            Err(error) => return Err(files::storage("leer", &path, &error)),
        };
        let unusable = |reason: String| {
            Error::new(
                code::INVALID_INDEX,
                format!("{INDEX} no se pudo leer y se deja como está: {reason}."),
            )
        };
        let index: SampleIndex =
            serde_json::from_slice(&bytes).map_err(|error| unusable(error.to_string()))?;
        if index.contract != entry::CONTRACT {
            return Err(unusable(format!("dice «{}»", index.contract)));
        }
        Ok(index)
    }

    fn save(&self, index: &SampleIndex) -> Result<()> {
        let value: Value = serde_json::to_value(index)
            .map_err(|error| Error::new(code::INVALID_SAMPLE, format!("{INDEX}: {error}.")))?;
        files::replace(&self.index_path(), &json::pretty(&value))
    }

    /// Copies `source` in. `decoder` reads what is not a plain WAV. A cut is written as a 24-bit WAV.
    pub fn add(
        &self,
        source: &Path,
        new: NewSample,
        decoder: &dyn AudioDecoder,
        now: Timestamp,
    ) -> Result<Added> {
        let probe = audio::probe(source, decoder)?;
        let hash = files::hash(source)?.0;
        let mut index = self.load()?;
        let cut = match new.cut {
            Some(cut) => wanted_cut(probe.duration_s, cut)?,
            None if probe.needs_cut() => {
                return Ok(Added::NeedsCut {
                    duration_s: probe.duration_s,
                });
            }
            None => None,
        };
        if let Some(same) = index
            .samples
            .iter()
            .find(|sample| is_same(sample, &hash, cut))
        {
            return Ok(Added::Duplicate(same.clone()));
        }

        let id = nu9ve_json::uid()?;
        let stem = source.file_stem().unwrap_or_default().to_string_lossy();
        let title = new
            .name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(&stem);
        let slug: String = naming::slug(title)
            .unwrap_or_else(|| "sample".into())
            .chars()
            .take(60)
            .collect();
        // What Windows does not play is kept whole as a WAV.
        let whole = Cut {
            start_s: 0.0,
            duration_s: probe.duration_s,
        };
        let written = cut.or_else(|| audio::is_foreign(source).then_some(whole));
        let extension = match written {
            Some(_) => "wav".into(),
            None => audio::extension(source),
        };
        let file = format!("{slug}-{}.{extension}", &id[..8]);
        let destination = self.folder.join(&file);
        let temporary = Temporary(self.folder.join(format!(".{file}.tmp")));
        std::fs::create_dir_all(&self.folder)
            .map_err(|error| files::storage("crear", &self.folder, &error))?;
        let stored = match written {
            Some(cut) => audio::write_cut(source, probe, cut, &temporary.0, decoder)?,
            None => {
                std::fs::copy(source, &temporary.0)
                    .map_err(|error| files::storage("copiar", source, &error))?;
                probe
            }
        };
        let stored_hash = match written {
            Some(_) => files::hash(&temporary.0)?.0,
            None => hash.clone(),
        };
        std::fs::rename(&temporary.0, &destination)
            .map_err(|error| files::storage("guardar", &destination, &error))?;

        let origin = (written.is_some() || new.app.is_some()).then(|| SampleOrigin {
            app: new.app.map(str::to_owned),
            id: new.app_id.map(str::to_owned),
            path: Some(source.to_string_lossy().into_owned()),
            sha256: hash,
            start: cut.map(|cut| cut.start_s),
            duration: cut.map(|cut| cut.duration_s),
        });
        let entry = SampleEntry {
            id,
            name: title.to_owned(),
            file,
            sha256: stored_hash,
            duration: stored.duration_s,
            channels: stored.channels,
            sample_rate: stored.sample_rate,
            gain: 0.0,
            mode: Mode::OneShot,
            tags: Vec::new(),
            color: None,
            origin,
            added: now,
            extra: serde_json::Map::new(),
        };
        index.samples.push(entry.clone());
        if let Err(error) = self.save(&index) {
            let _ = std::fs::remove_file(&destination);
            return Err(error);
        }
        Ok(Added::Added(entry))
    }

    /// Changes what the person can edit. The file and what it is stay.
    pub fn update(&self, id: &str, change: SampleChange) -> Result<SampleEntry> {
        let mut index = self.load()?;
        let entry = index
            .samples
            .iter_mut()
            .find(|sample| sample.id == id)
            .ok_or_else(|| not_found(id))?;
        let invalid = |message: &str| Err(Error::new(code::INVALID_SAMPLE, message));
        if let Some(name) = change.name {
            let name = name.trim();
            if name.is_empty() {
                return invalid("Un sample necesita un nombre.");
            }
            entry.name = name.to_owned();
        }
        if let Some(mode) = change.mode {
            entry.mode = mode;
        }
        if let Some(gain) = change.gain_db {
            if !gain.is_finite() {
                return invalid("La ganancia tiene que ser un número.");
            }
            entry.gain = gain.clamp(MIN_GAIN_DB, MAX_GAIN_DB);
        }
        if let Some(tags) = change.tags {
            entry.tags = tags;
        }
        if let Some(color) = change.color {
            let is_known = |color: &str| nu9ve_ipc::installed::COLORS.contains(&color);
            if !color.as_deref().is_none_or(is_known) {
                return invalid("Ese color no es uno de los nueve de un controlador.");
            }
            entry.color = color;
        }
        let entry = entry.clone();
        self.save(&index)?;
        Ok(entry)
    }

    /// Takes a sample out of the index, and then its file goes to the trash. An error of the trash means the
    /// sample is already out and its file is still in the folder.
    pub fn remove(&self, id: &str, trash: &Trash) -> Result<()> {
        let mut index = self.load()?;
        let at = index
            .samples
            .iter()
            .position(|sample| sample.id == id)
            .ok_or_else(|| not_found(id))?;
        let entry = index.samples.remove(at);
        self.save(&index)?;
        trash.take(&self.path(&entry))
    }
}

/// Removes the file when it goes away, unless it was already moved to its place.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn not_found(id: &str) -> Error {
    Error::new(code::NOT_FOUND, format!("No hay un sample «{id}»."))
}

/// Whether `sample` is this stretch, or the whole, of the file with this hash.
fn is_same(sample: &SampleEntry, hash: &str, cut: Option<Cut>) -> bool {
    let origin = sample
        .origin
        .as_ref()
        .filter(|origin| origin.sha256 == hash);
    match cut {
        Some(cut) => origin.is_some_and(|origin| {
            is_close(origin.start, cut.start_s) && is_close(origin.duration, cut.duration_s)
        }),
        None => sample.sha256 == hash || origin.is_some_and(|origin| origin.start.is_none()),
    }
}

/// Reading a decimal back from the index may change its last bit.
fn is_close(kept: Option<f64>, wanted: f64) -> bool {
    kept.is_some_and(|kept| (kept - wanted).abs() < 1e-9)
}

/// The cut inside the file; `None` when it asks for the whole, which is just a copy.
fn wanted_cut(whole_s: f64, cut: Cut) -> Result<Option<Cut>> {
    let start_s = cut.start_s.max(0.0);
    let duration_s = cut.duration_s.min(whole_s - start_s);
    let fits = start_s < whole_s
        && cut.duration_s <= MAX_DURATION_S + TOLERANCE_S
        && duration_s >= MIN_DURATION_S;
    if !fits {
        return Err(Error::new(
            code::BAD_CUT,
            "El corte tiene que empezar dentro del archivo y durar entre 0,1 y 30 s.",
        ));
    }
    let is_whole = start_s == 0.0 && duration_s >= whole_s - TOLERANCE_S;
    Ok((!is_whole).then_some(Cut {
        start_s,
        duration_s,
    }))
}
