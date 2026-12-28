//! Where everything goes. The cases of StalkerPathsTests.swift, with the folders of Windows.
#![cfg(windows)]

mod common;

use common::{code, env};
use stalker_suite::paths::{self, QA_VARIABLE};
use stalker_suite::{Paths, Trash};
use std::path::{Path, PathBuf};

const LOCAL: (&str, &str) = ("LOCALAPPDATA", r"C:\Users\ana\AppData\Local");

fn videos() -> Option<PathBuf> {
    Some(PathBuf::from(r"E:\Videos"))
}

#[test]
fn production_paths_live_in_the_persons_folders() {
    let paths = Paths::new(&env(&[LOCAL]), videos()).unwrap();
    assert!(!paths.is_qa());
    for (path, wanted) in [
        (paths.presets(), "presets.json"),
        (paths.library_pointer(), "library.json"),
        (paths.scenes(), "scenes.json"),
        (paths.settings(), "settings.json"),
        (paths.agent_changes(), "agent-changes.ndjson"),
        (paths.retitle(), "retitle"),
    ] {
        let folder = Path::new(r"C:\Users\ana\AppData\Local\Stalker");
        assert_eq!(path, folder.join(wanted));
    }
    assert_eq!(paths.default_library, Path::new(r"E:\Videos\Stalker"));
    let suite = Path::new(r"C:\Users\ana\AppData\Local\nu9ve");
    for (folder, name) in [
        (&paths.suite.engines, "engines"),
        (&paths.suite.installed, "installed"),
        (&paths.suite.recording, "recording"),
        (&paths.suite.items, "items"),
        (&paths.suite.settings, "settings"),
        (&paths.suite.controllers, "controllers"),
        (&paths.suite.lights, "lights"),
        (&paths.suite.agent, "agent"),
    ] {
        assert_eq!(folder.as_deref(), Some(suite.join(name).as_path()));
    }
    assert_eq!(Trash::for_paths(&paths), Trash::RecycleBin);
}

#[test]
fn the_qa_root_replaces_every_production_path() {
    let env = env(&[LOCAL, (QA_VARIABLE, "D:\\qa\\")]);
    let paths = Paths::new(&env, videos()).unwrap();
    let root = Path::new(r"D:\qa");
    assert_eq!(paths.qa_root.as_deref(), Some(root));
    assert_eq!(paths.default_library, root.join(r"Videos\Stalker"));
    assert_eq!(paths.support, root.join(r"AppData\Local\Stalker"));
    let suite = &paths.suite;
    for folder in [
        &suite.engines,
        &suite.installed,
        &suite.recording,
        &suite.items,
        &suite.settings,
        &suite.controllers,
        &suite.lights,
        &suite.agent,
    ] {
        assert!(folder.as_ref().unwrap().starts_with(root), "{folder:?}");
    }
    assert_eq!(
        Trash::for_paths(&paths),
        Trash::Folder(root.join("Papelera"))
    );
}

#[test]
fn an_empty_qa_root_is_none_and_a_relative_one_is_an_error() {
    let relative = env(&[LOCAL, (QA_VARIABLE, r"relative\qa")]);
    let error = Paths::new(&relative, videos()).unwrap_err();
    assert_eq!(error.code, paths::code::BAD_QA_ROOT);
    for value in ["", "  "] {
        let paths = Paths::new(&env(&[LOCAL, (QA_VARIABLE, value)]), videos()).unwrap();
        assert!(!paths.is_qa(), "{value:?}");
        assert!(paths.support.starts_with(LOCAL.1));
    }
}

#[test]
fn each_contracts_variable_wins_and_a_relative_one_gives_no_folder() {
    let env = env(&[
        LOCAL,
        (QA_VARIABLE, r"D:\qa"),
        ("NU9VE_ITEMS_DIR", r"D:\x-items"),
        ("NU9VE_RECORDING_DIR", r"qa\recording"),
        ("NU9VE_ENGINES_DIR", "engines"),
        ("NU9VE_AGENT_DIR", r"D:\suite\agent"),
    ]);
    let suite = Paths::new(&env, videos()).unwrap().suite;
    assert_eq!(suite.items.as_deref(), Some(Path::new(r"D:\x-items")));
    assert_eq!(suite.recording, None);
    assert_eq!(suite.engines, None);
    assert_eq!(suite.lights.as_deref(), Some(Path::new(r"D:\suite\lights")));
}

/// A QA agent's environment without the explicit folder never sees the person's engines.
#[test]
fn an_agent_folder_alone_turns_the_registry_off() {
    let env = env(&[LOCAL, ("NU9VE_AGENT_DIR", r"D:\suite\agent")]);
    let suite = Paths::new(&env, videos()).unwrap().suite;
    assert_eq!((suite.engines, suite.installed), (None, None));
}

#[test]
fn without_the_systems_folders_it_says_which_is_missing() {
    let missing = Paths::new(&env(&[]), videos());
    assert_eq!(code(missing), paths::code::NO_LOCAL_FOLDER);
    let missing = Paths::new(&env(&[LOCAL]), None);
    assert_eq!(code(missing), paths::code::NO_VIDEOS_FOLDER);
    let profile = env(&[LOCAL, ("USERPROFILE", r"C:\Users\ana")]);
    assert_eq!(
        Paths::new(&profile, None).unwrap().default_library,
        Path::new(r"C:\Users\ana\Videos\Stalker")
    );
}
