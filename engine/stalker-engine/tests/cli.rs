//! The command line from the outside: what it prints, where, and its exit codes.
#![cfg(windows)]

use stalker_session::{
    MANIFEST, MediaTime, Producer, Real, RecordingPreset, ScreenGeometry, ScreenTarget,
    SessionManifest, SessionStatus, create, layout,
};
use stalker_voice::{SampleFormat, WavWriter, WaveFormat};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::TempDir;

const HEADER: &str = r#"{"type":"header","schema":"stalker-events/1","timescale":1000000,"clock":"qpc","sessionID":"F75AA72E-E8BD-4D30-A41C-247AA7027249","keyboard":"shortcuts","mouse":false,"screens":[]}"#;

struct Answer {
    code: i32,
    text: String,
    errors: String,
}

/// Runs the engine with a home of its own.
fn run(home: &Path, arguments: &[&str]) -> Answer {
    let output = Command::new(env!("CARGO_BIN_EXE_stalker-engine"))
        .args(arguments)
        .env("STALKER_QA_ROOT", home)
        .env_remove("NU9VE_ITEMS_DIR")
        .env_remove("NUUN_ENGINE")
        .env_remove("STALKER_ARCHIVER")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    Answer {
        code: output.status.code().unwrap(),
        text: text(output.stdout),
        errors: text(output.stderr),
    }
}

/// An interrupted session: one second of microphone, without its duration.
fn session(library: &TempDir) -> PathBuf {
    let mut preset = RecordingPreset::new("Prueba").unwrap();
    preset.microphone_enabled = true;
    preset.system_audio_enabled = false;
    let screen = ScreenTarget {
        label: "Prueba".to_owned(),
        width: 64,
        height: 64,
        geometry: ScreenGeometry {
            display_uuid: None,
            x: Real(0.0),
            y: Real(0.0),
            width: Real(64.0),
            height: Real(64.0),
            point_pixel_scale: Real(1.0),
        },
    };
    let producer = Producer::windows("0.1.0");
    let mut manifest =
        SessionManifest::for_capture(preset, &[screen], "display:prueba", &producer).unwrap();
    manifest.status = SessionStatus::Interrupted;
    manifest.failure = Some("Se fue la luz.".to_owned());
    let time = |value| MediaTime {
        value,
        timescale: 10_000_000,
    };
    let microphone = &mut manifest.tracks[1];
    microphone.accepted_samples = 48_000;
    microphone.first_pts = Some(time(0));
    microphone.last_end_pts = Some(time(10_000_000));
    let source = microphone.relative_path.clone();
    let folder = create(library.path(), &manifest, 0).unwrap();

    let format = WaveFormat {
        sample_rate: 48_000,
        channels: 1,
        sample: SampleFormat::Pcm16,
    };
    let mut file = WavWriter::create(&folder.join(source), format).unwrap();
    let samples: Vec<f32> = (0..48_000)
        .map(|frame| (frame as f32 / 48_000.0 * std::f32::consts::TAU * 440.0).sin() * 0.25)
        .collect();
    file.write(&samples).unwrap();
    file.finish().unwrap();
    std::fs::write(folder.join(layout::EVENTS), format!("{HEADER}\nrota\n")).unwrap();
    folder
}

/// The files of a session with their bytes, to see that nothing changed.
fn contents(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(contents(&path));
        } else {
            let bytes = std::fs::read(&path).unwrap();
            found.push((path, bytes));
        }
    }
    found.sort();
    found
}

#[test]
fn a_wrong_order_gets_the_help_in_the_error_output() {
    let home = tempfile::tempdir().unwrap();
    let wrong: [&[&str]; 3] = [&[], &["otra"], &["backup", "a.stalker"]];
    for arguments in wrong {
        let answer = run(home.path(), arguments);
        assert_eq!(answer.code, 2);
        assert_eq!(answer.text, "");
        assert!(answer.errors.starts_with("Uso:\n  stalker-engine backup"));
    }
    let answer = run(home.path(), &["archived", "C:\\Videos", "--trash"]);
    assert_eq!(answer.code, 2);
    assert!(
        answer
            .errors
            .starts_with("La liberación se hace desde nüün")
    );
    let answer = run(home.path(), &["retitle", "a.stalker", "Demo", "MX"]);
    assert_eq!(answer.code, 2);
    assert!(answer.errors.starts_with("Uso: stalker-engine retitle"));
}

#[test]
fn without_nuun_its_orders_say_so_and_change_nothing() {
    let home = tempfile::tempdir().unwrap();
    let library = tempfile::tempdir().unwrap();
    let folder = session(&library);
    let before = contents(&folder);
    let answer = run(home.path(), &["archived", library.path().to_str().unwrap()]);
    assert_eq!((answer.code, answer.text.as_str()), (1, ""));
    assert!(answer.errors.contains("nüün no está instalada"));
    let answer = run(
        home.path(),
        &[
            "retitle",
            folder.to_str().unwrap(),
            "Demo",
            "MX",
            "--confirm-no-external-consumers",
        ],
    );
    assert_eq!(answer.code, 1);
    assert!(
        answer
            .errors
            .starts_with("Retitle sin confirmar: nuun_not_found: "),
        "{}",
        answer.errors
    );
    assert_eq!(contents(&folder), before);
}

#[test]
fn nuun_asks_what_stalker_can_do() {
    let home = tempfile::tempdir().unwrap();
    let answer = run(home.path(), &["nuun-retitle", "capabilities", "--json"]);
    assert_eq!((answer.code, answer.errors.as_str()), (0, ""));
    assert_eq!(
        answer.text,
        "{\"capabilities\":[\"stalker-coordinated-retitle/1\"],\"schema\":\"stalker-capabilities/1\"}\n"
    );
    let answer = run(home.path(), &["nuun-retitle", "status", "--json"]);
    assert_eq!((answer.code, answer.text.as_str()), (1, ""));
    assert!(answer.errors.starts_with("invalid_request: "));
}

#[test]
fn the_digest_reads_the_notes_of_this_run() {
    let home = tempfile::tempdir().unwrap();
    let answer = run(home.path(), &["notes", "digest"]);
    assert_eq!((answer.code, answer.errors.as_str()), (0, ""));
    assert!(answer.text.starts_with("# Notas de Stalker · 0 notas\n"));
    assert!(answer.text.ends_with("No hay notas.\n"));
    let answer = run(home.path(), &["notes", "digest", "--format", "json"]);
    assert_eq!(answer.text, "{\"groups\":[],\"since\":null,\"total\":0}\n");
    let answer = run(home.path(), &["notes", "digest", "--since", "ayer"]);
    assert_eq!(answer.code, 2);
    assert!(answer.errors.starts_with("--since no se entiende"));
}

#[test]
fn a_session_is_described_without_touching_it() {
    let library = tempfile::tempdir().unwrap();
    let folder = session(&library);
    let before = contents(&folder);
    let answer = run(library.path(), &["inspect", folder.to_str().unwrap()]);
    assert_eq!((answer.code, answer.errors.as_str()), (0, ""));
    for expected in [
        " · interrupted · 0.00 s\n",
        "Origen: t=0 de cada archivo = epoch de la sesión\n",
        " · 48000 muestras",
        "Derivados: voz=— eventos=— highlights=—\n",
        "Fallo: Se fue la luz.\n",
        " bytes · 1.000 s · 0.7",
        " Mbps · wav\n",
        "  audio lpcm · 48000 Hz × 1 · bits/sample 16 (0 = consultar codec)\n",
    ] {
        assert!(
            answer.text.contains(expected),
            "{expected}\n{}",
            answer.text
        );
    }
    let info = run(library.path(), &["info", folder.to_str().unwrap()]);
    assert!(answer.text.starts_with(&info.text));
    assert_eq!(contents(&folder), before);
}

#[test]
fn what_is_recovered_goes_to_a_new_file_outside() {
    let library = tempfile::tempdir().unwrap();
    let folder = session(&library);
    let before = contents(&folder);
    let path = |name: &str| library.path().join(name).to_str().unwrap().to_owned();
    let bundle = folder.to_str().unwrap();

    let voice = path("voz.wav");
    let answer = run(library.path(), &["voice", bundle, &voice]);
    assert_eq!((answer.code, answer.errors.as_str()), (0, ""));
    assert!(answer.text.starts_with("Voz guardada: "));
    assert!(answer.text.contains(" · 1 canal(es) · ganancia "));
    assert!(Path::new(&voice).is_file());

    let highlights = path("atajos.json");
    let answer = run(library.path(), &["highlights", bundle, &highlights]);
    assert_eq!(answer.code, 0, "{}", answer.errors);
    assert!(answer.text.ends_with("(0 eventos, 1 líneas ilegibles)\n"));

    // Never over another file, nor inside a session.
    let again = run(library.path(), &["voice", bundle, &voice]);
    assert_eq!(again.code, 1);
    assert!(again.errors.starts_with("El destino ya existe"));
    let inside = folder.join("otra.wav");
    let answer = run(library.path(), &["voice", bundle, inside.to_str().unwrap()]);
    assert_eq!(answer.code, 1);
    assert!(answer.errors.contains("fuera de cualquier bundle .stalker"));

    let answer = run(library.path(), &["backup", bundle, &path("respaldo.mp4")]);
    assert_eq!(answer.code, 1);
    assert!(
        answer
            .errors
            .contains("El micrófono no se usa como sustituto")
    );
    assert_eq!(contents(&folder), before);
}

#[test]
fn a_folder_that_is_not_a_session_is_an_error() {
    let folder = tempfile::tempdir().unwrap();
    let answer = run(folder.path(), &["info", folder.path().to_str().unwrap()]);
    assert_eq!(answer.code, 1);
    assert!(answer.errors.contains(MANIFEST));
}

#[test]
fn notes_are_classified_even_if_there_are_none() {
    let home = tempfile::tempdir().unwrap();
    let answer = run(home.path(), &["notes", "classify", "--dry-run"]);
    assert_eq!((answer.code, answer.errors.as_str()), (0, ""));
    assert!(answer.text.starts_with("Vocabulario: "));
    assert!(
        answer
            .text
            .ends_with("0 notas · 0 cambiarían (sin escribir: --dry-run)\n")
    );
}

#[test]
fn an_unknown_preset_does_not_record() {
    let home = tempfile::tempdir().unwrap();
    let answer = run(
        home.path(),
        &["record", "--preset", "Ninguno", "--seconds", "1"],
    );
    assert_eq!(answer.code, 1);
    assert!(answer.errors.starts_with("No hay un preset «Ninguno»"));
}
