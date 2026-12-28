//! The methods of the samples, over the library of the QA root.
#![cfg(windows)]

mod common;

use common::Rig;
use serde_json::{Value, json};
use stalker_voice::{SampleFormat, WavWriter, WaveFormat};
use std::path::{Path, PathBuf};

/// A tone in mono at 8 kHz.
fn tone(folder: &Path, name: &str, seconds: usize) -> PathBuf {
    let path = folder.join(name);
    let format = WaveFormat {
        sample_rate: 8_000,
        channels: 1,
        sample: SampleFormat::Pcm16,
    };
    let mut writer = WavWriter::create(&path, format).unwrap();
    let samples: Vec<f32> = (0..seconds * 8_000)
        .map(|at| (at as f32 * 0.05).sin() * 0.3)
        .collect();
    writer.write(&samples).unwrap();
    writer.finish().unwrap();
    path
}

#[test]
fn a_sample_is_added_changed_and_removed() {
    let rig = Rig::new();
    let source = tone(rig.root.path(), "Caja.wav", 1);
    let added = rig.ask("sample_add", json!({"path": source}));
    let sample = &added["sample"];
    assert_eq!(added["duplicate"], false);
    assert_eq!(sample["name"], "Caja");
    assert_eq!(sample["mode"], "one_shot");
    assert_eq!(sample["missing"], false);
    assert!((sample["seconds"].as_f64().unwrap() - 1.0).abs() < 0.001);
    assert!(Path::new(sample["path"].as_str().unwrap()).is_file());
    let again = rig.ask("sample_add", json!({"path": source}));
    assert_eq!(again["duplicate"], true);
    assert_eq!(again["sample"]["id"], sample["id"]);

    let id = sample["id"].clone();
    rig.ask(
        "sample_update",
        json!({"id": id, "name": "Tarola", "mode": "loop", "gain_db": -3.5, "color": "red"}),
    );
    // Without the key the color stays, and with null it goes.
    rig.ask("sample_update", json!({"id": id, "mode": "hold"}));
    let listed = rig.ask("samples_list", json!({}));
    let sample = &listed["samples"][0];
    assert_eq!(sample["name"], "Tarola");
    assert_eq!(sample["mode"], "hold");
    assert_eq!(sample["gain_db"], -3.5);
    assert_eq!(sample["color"], "red");
    rig.ask("sample_update", json!({"id": id, "color": null}));
    let listed = rig.ask("samples_list", json!({}));
    assert_eq!(listed["samples"][0]["color"], Value::Null);
    assert!(Path::new(listed["folder"].as_str().unwrap()).is_dir());

    rig.ask("sample_remove", json!({"id": id}));
    let listed = rig.ask("samples_list", json!({}));
    assert_eq!(listed["samples"], json!([]));
    assert_eq!(rig.refused("sample_remove", json!({"id": id})), "not_found");
}

#[test]
fn one_that_is_too_long_asks_for_a_cut() {
    let rig = Rig::new();
    let source = tone(rig.root.path(), "Larga.wav", 40);
    let failure = rig.call("sample_add", json!({"path": source})).unwrap_err();
    assert_eq!(failure.code, "needs_cut");
    assert!((failure.details["duration_s"].as_f64().unwrap() - 40.0).abs() < 0.001);
    let cut = json!({"path": source, "cut_start_s": 5, "cut_duration_s": 2.5});
    let sample = rig.ask("sample_add", cut)["sample"].clone();
    assert!((sample["seconds"].as_f64().unwrap() - 2.5).abs() < 0.01);
}

#[test]
fn what_is_not_a_sample_says_why() {
    let rig = Rig::new();
    let refused = |params: Value| rig.refused("sample_add", params);
    assert_eq!(refused(json!({"path": "Caja.wav"})), "invalid_params");
    let source = tone(rig.root.path(), "Caja.wav", 1);
    assert_eq!(
        refused(json!({"path": source, "cut_start_s": 0.2})),
        "invalid_params"
    );
    let other = rig.root.path().join("Caja.ogg");
    std::fs::write(&other, "no").unwrap();
    assert_eq!(refused(json!({"path": other})), "unsupported_audio");
    let mode = json!({"id": "x", "mode": "siempre"});
    assert_eq!(rig.refused("sample_update", mode), "invalid_params");
}
