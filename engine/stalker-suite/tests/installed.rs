//! Stalker's records for the suite. The cases of StalkerInstalledTests.swift and of the host in
//! StalkerNotesEngineTests.swift, always in a temporary folder.
#![cfg(windows)]

mod common;

use common::{Sleeper, code, env, read_json, text};
use nu9ve_ipc::Registration;
use nu9ve_ipc::installed::{Serve, color, read};
use serde_json::json;
use stalker_suite::Paths;
use stalker_suite::installed::{self, Published, publish, register};
use stalker_suite::paths::QA_VARIABLE;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn bundle(folder: &Path) -> PathBuf {
    let bundle = folder.join("Stalker");
    fs::create_dir_all(&bundle).unwrap();
    fs::write(bundle.join(installed::ENGINE), "MZ").unwrap();
    bundle
}

#[test]
fn an_installed_stalker_writes_its_record_for_the_agent() {
    let root = tempdir().unwrap();
    let local = root.path().join("Local");
    let env = env(&[("LOCALAPPDATA", text(&local))]);
    let paths = Paths::new(&env, Some(root.path().join("Videos"))).unwrap();
    let bundle = bundle(&local.join("Programs"));
    let publish = || publish(&paths, &env, &bundle, "0.5.0").unwrap();
    assert_eq!(publish(), Published::Written);

    let folder = local.join("nu9ve").join("installed");
    let record = read(&folder, "stalker").unwrap().unwrap().unwrap();
    assert_eq!(record.bundle, bundle);
    assert_eq!(record.engine, "stalker-engine.exe");
    assert_eq!(record.serve, Serve::Lines);
    assert_eq!((record.profile_arg, record.team_id), (false, None));
    assert_eq!(record.app_version, "0.5.0");
    assert_eq!(color(&folder, "stalker"), Some("red"));
    // The same start again writes nothing.
    assert_eq!(publish(), Published::Unchanged);
}

#[test]
fn a_build_that_is_not_installed_or_a_qa_run_needs_an_explicit_folder() {
    let root = tempdir().unwrap();
    let local = root.path().join("Local");
    let videos = || Some(root.path().join("Videos"));
    let person = env(&[("LOCALAPPDATA", text(&local))]);
    let paths = Paths::new(&person, videos()).unwrap();
    let build = bundle(&root.path().join("target"));
    assert_eq!(
        publish(&paths, &person, &build, "0.5.0"),
        Ok(Published::Skipped)
    );

    let installed = bundle(&local.join("Programs"));
    let qa_root = root.path().join("qa");
    let qa = [
        ("LOCALAPPDATA", text(&local)),
        (QA_VARIABLE, text(&qa_root)),
    ];
    let quiet = env(&qa);
    let paths = Paths::new(&quiet, videos()).unwrap();
    assert_eq!(
        publish(&paths, &quiet, &installed, "0.5.0"),
        Ok(Published::Skipped)
    );
    assert!(!local.join("nu9ve").exists() && !qa_root.exists());

    let folder = root.path().join("installed");
    let explicit = env(&[qa[0], qa[1], ("NU9VE_INSTALLED_DIR", text(&folder))]);
    let paths = Paths::new(&explicit, videos()).unwrap();
    assert_eq!(
        publish(&paths, &explicit, &build, "0.5.0"),
        Ok(Published::Written)
    );
    assert!(folder.join("stalker.json").is_file());
}

#[test]
fn the_engines_record_names_this_process_and_goes_away() {
    let root = tempdir().unwrap();
    let folder = root.path().join("engines");
    let env = env(&[
        (QA_VARIABLE, text(root.path())),
        ("NU9VE_ENGINES_DIR", text(&folder)),
    ]);
    let paths = Paths::new(&env, None).unwrap();
    let pipe = r"\\.\pipe\stalker-engine-test";
    let registration = register(&paths, pipe, "0.6.0", "0.1.0").unwrap();
    let file = folder.join("stalker.json");
    let record = read_json(&file);
    let me = nu9ve_ipc::process(std::process::id()).unwrap();
    for (key, wanted) in [
        ("contract", json!("nu9ve-registry/1")),
        ("app", json!("stalker")),
        ("app_version", json!("0.6.0")),
        ("pid", json!(std::process::id())),
        ("process_start_us", json!(me.start_us)),
        ("transport", json!({"kind": "pipe", "name": pipe})),
        (
            "engine",
            json!({
                "contract": "nu9ve-engine/1", "protocol": "stalker-engine/1", "engine": "rust",
                "version": "0.1.0",
            }),
        ),
        ("capabilities", json!(["mcp_tools_v1"])),
    ] {
        assert_eq!(record[key], wanted, "{key}");
    }
    drop(registration);
    assert!(!file.exists());
}

/// §5: the record of another live process is not replaced; a stale one is.
#[test]
fn another_open_stalker_keeps_its_record() {
    let root = tempdir().unwrap();
    let env = env(&[(QA_VARIABLE, text(root.path()))]);
    let paths = Paths::new(&env, None).unwrap();
    let folder = paths.suite.engines.clone().unwrap();
    let pipe = r"\\.\pipe\stalker-engine-test";
    drop(register(&paths, pipe, "0.6.0", "0.1.0").unwrap());

    let mut other = Sleeper::start();
    let start = nu9ve_ipc::process(other.pid()).unwrap().start_us;
    let mut record = nu9ve_ipc::Record::for_current_process(
        "stalker",
        "0.6.0",
        nu9ve_ipc::Transport::Pipe { name: pipe.into() },
        nu9ve_ipc::EngineRef {
            contract: "nu9ve-engine/1".into(),
            protocol: installed::PROTOCOL.into(),
            engine: "rust".into(),
            version: "0.1.0".into(),
        },
        Vec::new(),
    )
    .unwrap();
    (record.pid, record.process_start_us) = (other.pid(), start);
    let _theirs = Registration::register(&folder, &record).unwrap();
    let refused = register(&paths, pipe, "0.6.0", "0.1.0").map(|_| ());
    assert_eq!(code(refused), installed::code::ENGINE_RUNNING);

    other.kill();
    let ours = register(&paths, pipe, "0.6.0", "0.1.0").unwrap();
    assert!(ours.is_some());
    assert_eq!(
        read_json(&folder.join("stalker.json"))["pid"],
        std::process::id()
    );
}
