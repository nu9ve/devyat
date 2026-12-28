//! The sample library. The cases of SampleLibraryTests.swift.

mod common;

use common::{code, text};
use serde_json::json;
use stalker_session::{Error, Result, Timestamp};
use stalker_suite::Trash;
use stalker_suite::samples::{
    Added, AudioDecoder, Cut, INDEX, Mode, NewSample, Probe, SampleChange, SampleEntry,
    SampleIndex, SampleLibrary, code as sample_code,
};
use stalker_voice::{SampleFormat, WavReader, WavWriter, WaveFormat};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

/// A system that reads nothing but plain WAV.
struct NoDecoder;

impl AudioDecoder for NoDecoder {
    fn probe(&self, _: &Path) -> Result<Probe> {
        Err(Error::new("no_decoder", "Sin decodificador."))
    }

    fn decode(&self, _: &Path, _: Cut, _: &mut dyn FnMut(&[f32]) -> Result<()>) -> Result<()> {
        Err(Error::new("no_decoder", "Sin decodificador."))
    }
}

/// An M4A of 40 s in stereo at 1 kHz, which hands over more than the cut asks for.
struct FakeM4a;

impl AudioDecoder for FakeM4a {
    fn probe(&self, _: &Path) -> Result<Probe> {
        Ok(Probe {
            duration_s: 40.0,
            channels: 2,
            sample_rate: 1000.0,
        })
    }

    fn decode(&self, _: &Path, cut: Cut, sink: &mut dyn FnMut(&[f32]) -> Result<()>) -> Result<()> {
        let blocks = (cut.duration_s * 1000.0 / 300.0) as usize + 2;
        (0..blocks).try_for_each(|_| sink(&[0.25; 600]))
    }
}

struct Fixture {
    root: TempDir,
    library: SampleLibrary,
}

impl Fixture {
    fn new() -> Self {
        let root = tempdir().unwrap();
        let library = SampleLibrary::new(&root.path().join("Library"));
        Self { root, library }
    }

    /// A tone in a 16-bit WAV.
    fn tone(&self, name: &str, seconds: f64, sample_rate: u32, channels: u16) -> PathBuf {
        let path = self.root.path().join(name);
        let format = WaveFormat {
            sample_rate,
            channels,
            sample: SampleFormat::Pcm16,
        };
        let mut writer = WavWriter::create(&path, format).unwrap();
        let samples: Vec<f32> = (0..(seconds * f64::from(sample_rate)) as usize)
            .flat_map(|at| vec![(at as f32 * 0.05).sin() * 0.3; usize::from(channels)])
            .collect();
        writer.write(&samples).unwrap();
        writer.finish().unwrap();
        path
    }

    fn try_add(&self, source: &Path, cut: Option<(f64, f64)>) -> Result<Added> {
        let new = NewSample {
            cut: cut.map(|(start_s, duration_s)| Cut {
                start_s,
                duration_s,
            }),
            ..NewSample::default()
        };
        self.library.add(source, new, &NoDecoder, Timestamp::now())
    }

    fn add(&self, source: &Path, cut: Option<(f64, f64)>) -> SampleEntry {
        match self.try_add(source, cut).unwrap() {
            Added::Added(entry) => entry,
            other => panic!("not added: {other:?}"),
        }
    }

    fn samples(&self) -> Vec<SampleEntry> {
        self.library.load().unwrap().samples
    }
}

fn hash(path: &Path) -> String {
    nu9ve_json::sha256_hex(&fs::read(path).unwrap())
}

fn assert_close(value: f64, wanted: f64) {
    assert!((value - wanted).abs() < 0.001, "{value} is not {wanted}");
}

#[test]
fn a_short_file_is_copied_whole() {
    let fixture = Fixture::new();
    let source = fixture.tone("Golpe fuerte.wav", 1.5, 48_000, 2);
    let entry = fixture.add(&source, None);
    assert_eq!(entry.name, "Golpe fuerte");
    assert!(entry.file.starts_with("Golpe-fuerte-") && entry.file.ends_with(".wav"));
    assert_close(entry.duration, 1.5);
    assert_eq!((entry.channels, entry.sample_rate), (2, 48_000.0));
    assert_eq!(entry.origin, None);
    assert_eq!(entry.sha256, hash(&source));
    assert_eq!(entry.sha256, hash(&fixture.library.path(&entry)));
    assert!(fixture.library.is_present(&entry));

    let index = fixture.library.load().unwrap();
    assert_eq!(index.contract, "stalker-samples/1");
    assert_eq!(index.samples, std::slice::from_ref(&entry));
    // Nothing temporary stays in the folder.
    let mut files: Vec<_> = fs::read_dir(fixture.library.folder())
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    let mut wanted = [entry.file.as_str(), INDEX];
    wanted.sort_unstable();
    assert_eq!(files, wanted);
}

#[test]
fn the_same_audio_is_not_copied_twice() {
    let fixture = Fixture::new();
    let source = fixture.tone("a.wav", 1.0, 48_000, 2);
    let first = fixture.add(&source, None);
    let copy = fixture.root.path().join("b.wav");
    fs::copy(&source, &copy).unwrap();
    assert_eq!(fixture.try_add(&copy, None), Ok(Added::Duplicate(first)));
    assert_eq!(fixture.samples().len(), 1);
}

#[test]
fn a_long_file_needs_a_cut_and_keeps_only_that() {
    let fixture = Fixture::new();
    let source = fixture.tone("toma larga.wav", 40.0, 8_000, 1);
    // On the Mac this keeps the first 30 s; here the person chooses.
    match fixture.try_add(&source, None).unwrap() {
        Added::NeedsCut { duration_s } => assert_close(duration_s, 40.0),
        other => panic!("{other:?}"),
    }
    assert!(!fixture.library.index_path().exists());

    let cut = fixture.add(&source, Some((12.0, 4.0)));
    assert!(cut.file.ends_with(".wav"));
    assert_close(cut.duration, 4.0);
    assert_eq!((cut.channels, cut.sample_rate), (1, 8_000.0));
    let stored = WavReader::open(&fixture.library.path(&cut)).unwrap();
    assert_eq!(stored.frames(), 32_000);
    assert_eq!(stored.format().sample, SampleFormat::Pcm24);
    let origin = cut.origin.clone().unwrap();
    assert_eq!(origin.path.as_deref(), Some(text(&source)));
    assert_eq!(origin.sha256, hash(&source));
    assert_eq!((origin.start, origin.duration), (Some(12.0), Some(4.0)));
    assert_ne!(cut.sha256, origin.sha256);

    // The same cut again is a duplicate; another stretch is not.
    let again = fixture.try_add(&source, Some((12.0, 4.0)));
    assert_eq!(again, Ok(Added::Duplicate(cut)));
    fixture.add(&source, Some((0.0, 30.0)));
    assert_eq!(fixture.samples().len(), 2);
}

#[test]
fn a_cut_must_fit_the_file() {
    let fixture = Fixture::new();
    let source = fixture.tone("x.wav", 2.0, 8_000, 1);
    for cut in [(3.0, 1.0), (0.0, 31.0), (0.0, 0.01), (0.0, f64::NAN)] {
        let refused = fixture.try_add(&source, Some(cut));
        assert_eq!(code(refused), sample_code::BAD_CUT, "{cut:?}");
    }
    // A cut past the end is shortened to the end.
    assert_close(fixture.add(&source, Some((1.5, 5.0))).duration, 0.5);
    // The whole file asked as a cut is a plain copy.
    let whole = fixture.add(&source, Some((0.0, 2.0)));
    assert_eq!((whole.origin, whole.sha256), (None, hash(&source)));
}

#[test]
fn only_audio_files_are_accepted() {
    let fixture = Fixture::new();
    let notes = fixture.root.path().join("notas.txt");
    fs::write(&notes, "hola").unwrap();
    let refused = fixture.try_add(&notes, None);
    assert_eq!(code(refused), sample_code::UNSUPPORTED);
    let broken = fixture.root.path().join("roto.wav");
    fs::write(&broken, "no es audio").unwrap();
    let refused = fixture.try_add(&broken, None).unwrap_err();
    assert_eq!(refused.code, sample_code::UNREADABLE);
    assert_eq!(refused.message, "No se pudo leer «roto.wav» como audio.");
    assert!(!fixture.library.index_path().exists());
}

#[test]
fn what_the_system_decodes_is_cut_to_its_length() {
    let fixture = Fixture::new();
    let source = fixture.root.path().join("voz.M4A");
    fs::write(&source, "m4a").unwrap();
    let new = NewSample {
        name: Some(" Voz "),
        cut: Some(Cut {
            start_s: 1.0,
            duration_s: 1.0,
        }),
        ..NewSample::default()
    };
    let added = fixture
        .library
        .add(&source, new, &FakeM4a, Timestamp::now());
    let Added::Added(entry) = added.unwrap() else {
        panic!("not added");
    };
    assert_eq!((entry.name.as_str(), entry.channels), ("Voz", 2));
    assert_eq!(entry.duration, 1.0);
    let stored = WavReader::open(&fixture.library.path(&entry)).unwrap();
    assert_eq!(stored.frames(), 1000);
}

/// Three seconds in stereo at 8 kHz: −0.5 on the left and 0.25 on the right.
fn frames(write: impl Fn(f32) -> Vec<u8>) -> Vec<u8> {
    [write(-0.5), write(0.25)].concat().repeat(3 * 8_000)
}

fn aiff(kind: &[u8; 4], coding: &[u8], bits: u16, data: &[u8]) -> Vec<u8> {
    let mut common = [
        2_u16.to_be_bytes(),
        [0, 0],
        24_000_u16.to_be_bytes(),
        bits.to_be_bytes(),
    ]
    .concat();
    // 8000 Hz in 80 bits.
    common.extend([0x40, 0x0B, 0xFA, 0, 0, 0, 0, 0, 0, 0]);
    common.extend(coding);
    let chunk =
        |name: &[u8], inside: &[u8]| [name, &(inside.len() as u32).to_be_bytes(), inside].concat();
    let sound = chunk(b"SSND", &[&[0; 8], data].concat());
    let inside = [
        &kind[..],
        &chunk(b"NAME", b"ab"),
        &chunk(b"COMM", &common),
        &sound,
    ]
    .concat();
    chunk(b"FORM", &inside)
}

fn caf(flags: u32, bits: u32, size: Option<i64>, data: &[u8]) -> Vec<u8> {
    let mut file = b"caff\0\x01\0\0desc".to_vec();
    file.extend(32_i64.to_be_bytes());
    file.extend(8_000_f64.to_be_bytes());
    file.extend(b"lpcm");
    for word in [flags, bits / 4, 1, 2, bits] {
        file.extend(word.to_be_bytes());
    }
    file.extend(b"data");
    file.extend(size.unwrap_or(data.len() as i64 + 4).to_be_bytes());
    file.extend([0; 4]);
    file.extend(data);
    file
}

#[test]
fn what_the_mac_writes_is_kept_as_wav() {
    let int16 = |value: f32| (value * 32_768.0) as i16;
    let int24 = |value: f32| (value * 8_388_608.0) as i32;
    let files = [
        (
            "a.aiff",
            aiff(
                b"AIFF",
                b"",
                16,
                &frames(|it| int16(it).to_be_bytes().to_vec()),
            ),
        ),
        (
            "b.aif",
            aiff(
                b"AIFF",
                b"",
                24,
                &frames(|it| int24(it).to_be_bytes()[1..].to_vec()),
            ),
        ),
        (
            "c.aifc",
            aiff(
                b"AIFC",
                b"sowt\0\0",
                16,
                &frames(|it| int16(it).to_le_bytes().to_vec()),
            ),
        ),
        (
            "d.aifc",
            aiff(
                b"AIFC",
                b"fl32\0\0",
                32,
                &frames(|it| it.to_be_bytes().to_vec()),
            ),
        ),
        (
            "e.caf",
            caf(1 | 2, 32, None, &frames(|it| it.to_le_bytes().to_vec())),
        ),
        (
            "f.CAF",
            caf(
                2,
                24,
                Some(-1),
                &frames(|it| int24(it).to_le_bytes()[..3].to_vec()),
            ),
        ),
    ];
    let fixture = Fixture::new();
    for (name, bytes) in files {
        let source = fixture.root.path().join(name);
        fs::write(&source, bytes).unwrap();
        let entry = fixture.add(&source, None);
        assert_eq!(
            (entry.channels, entry.sample_rate, entry.duration),
            (2, 8_000.0, 3.0),
            "{name}"
        );
        assert!(entry.file.ends_with(".wav"), "{name}");
        let mut stored = WavReader::open(&fixture.library.path(&entry)).unwrap();
        let mut samples = Vec::new();
        assert_eq!(
            stored.read(100_000, &mut samples).unwrap(),
            24_000,
            "{name}"
        );
        for pair in samples.chunks(2) {
            assert!(
                (pair[0] + 0.5).abs() < 1e-4 && (pair[1] - 0.25).abs() < 1e-4,
                "{name}: {pair:?}"
            );
        }
        let again =
            fixture
                .library
                .add(&source, NewSample::default(), &NoDecoder, Timestamp::now());
        assert!(matches!(again.unwrap(), Added::Duplicate(_)), "{name}");
    }
    // Compressed inside, or cut in its headers.
    let whole = aiff(b"AIFC", b"ulaw\0\0", 8, &[0; 64]);
    for bytes in [&whole[..], &whole[..30], b"caff"] {
        let source = fixture.root.path().join("no.aifc");
        fs::write(&source, bytes).unwrap();
        assert_eq!(
            fixture.try_add(&source, None).unwrap_err().code,
            sample_code::UNREADABLE
        );
    }
}

#[test]
fn editing_keeps_the_file_and_removing_sends_it_to_the_trash() {
    let fixture = Fixture::new();
    let entry = fixture.add(&fixture.tone("a.wav", 1.0, 48_000, 2), None);
    let change = SampleChange {
        name: Some("Aplauso".into()),
        mode: Some(Mode::Loop),
        gain_db: Some(40.0),
        tags: Some(vec!["risa".into()]),
        color: Some(Some("red".into())),
    };
    let edited = fixture.library.update(&entry.id, change).unwrap();
    let wanted = SampleEntry {
        name: "Aplauso".into(),
        mode: Mode::Loop,
        gain: 12.0,
        tags: vec!["risa".into()],
        color: Some("red".into()),
        ..entry.clone()
    };
    assert_eq!(edited, wanted);
    assert_eq!(fixture.samples(), [edited]);
    let bad = SampleChange {
        color: Some(Some("café".into())),
        ..SampleChange::default()
    };
    let refused = fixture.library.update(&entry.id, bad);
    assert_eq!(code(refused), sample_code::INVALID_SAMPLE);

    let bin = fixture.root.path().join("bin");
    let trash = Trash::Folder(bin.clone());
    fixture.library.remove(&entry.id, &trash).unwrap();
    assert!(!fixture.library.is_present(&entry));
    assert_eq!(fs::read_dir(bin).unwrap().count(), 1);
    assert!(fixture.samples().is_empty());
    assert_eq!(
        code(fixture.library.remove(&entry.id, &trash)),
        sample_code::NOT_FOUND
    );
}

/// An index of the Mac reads whole, and what Stalker does not know in it stays when it is written.
#[test]
fn the_index_round_trips_with_its_contract() {
    let fixture = Fixture::new();
    let document = json!({
        "contract": "stalker-samples/1",
        "later": 1,
        "samples": [{
            "id": "s1", "name": "Bombo", "file": "Bombo-s1.wav", "sha256": "ab", "duration": 0.4,
            "channels": 1, "sampleRate": 44100, "gain": 0, "mode": "hold", "tags": [],
            "origin": {"app": "soundbender", "id": "k1", "sha256": "cd"},
            "added": "1970-01-01T00:00:00Z", "future": {"a": true},
        }],
    });
    fs::create_dir_all(fixture.library.folder()).unwrap();
    fs::write(fixture.library.index_path(), document.to_string()).unwrap();
    let index: SampleIndex = fixture.library.load().unwrap();
    let sample = &index.samples[0];
    assert_eq!((sample.mode, sample.sample_rate), (Mode::Hold, 44_100.0));
    assert_eq!(sample.added.unix(), 0);

    let change = SampleChange {
        mode: Some(Mode::OneShot),
        ..SampleChange::default()
    };
    fixture.library.update("s1", change).unwrap();
    let written = common::read_json(&fixture.library.index_path());
    let mut wanted = document;
    wanted["samples"][0]["mode"] = "one_shot".into();
    assert_eq!(written, wanted);
}

#[test]
fn a_damaged_index_is_never_replaced() {
    let fixture = Fixture::new();
    let source = fixture.tone("a.wav", 1.0, 8_000, 1);
    fs::create_dir_all(fixture.library.folder()).unwrap();
    for damaged in ["{", r#"{"contract":"stalker-samples/2","samples":[]}"#] {
        fs::write(fixture.library.index_path(), damaged).unwrap();
        let refused = fixture.try_add(&source, None);
        assert_eq!(code(refused), sample_code::INVALID_INDEX);
        let kept = fs::read_to_string(fixture.library.index_path()).unwrap();
        assert_eq!(kept, damaged);
    }
}
