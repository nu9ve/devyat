//! The catalog and the states. The cases of StalkerActionsTests.swift, without the controller and the lights.

use nu9ve_commands::{Catalog, Level};
use stalker_session::Uuid;
use stalker_suite::actions::{
    ActionContext, ActionState, Arguments, CAPTURE_NOTE, CATALOG, NotesState, RecordingState,
    SELECT_PRESET, SELECT_SCENE, catalog, find, offered,
};
use stalker_suite::notes::NoteMode;
use std::collections::HashSet;

const PRESETS: [&str; 3] = [
    "0F1E2D3C-4B5A-4968-8776-655443322110",
    "1F1E2D3C-4B5A-4968-8776-655443322110",
    "2F1E2D3C-4B5A-4968-8776-655443322110",
];

fn preset(index: usize) -> Uuid {
    Uuid::parse(PRESETS[index]).unwrap()
}

fn context(recording: RecordingState) -> ActionContext {
    ActionContext {
        recording,
        can_record: true,
        presets: (0..3).map(preset).collect(),
        selected_preset: Some(preset(0)),
        ..ActionContext::default()
    }
}

fn arguments(first: &str) -> Arguments {
    Arguments {
        presets: vec![(preset(0), first.into()), (preset(1), String::new())],
        scenes: vec![("pantalla".into(), "Pantalla".into())],
    }
}

#[test]
fn ids_are_unique_and_stable() {
    let ids: Vec<_> = CATALOG.iter().map(|action| action.id).collect();
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    assert_eq!(
        ids,
        [
            "recording.toggle",
            "recording.marker",
            "preset.select",
            "preset.next",
            "preset.previous",
            "scene.window.toggle",
            "scene.select",
            "scene.pip.toggle",
            "scene.pip.corner.next",
            "notes.capture",
            "lights.look.select",
            "lights.toggle",
            "lights.brightness",
        ]
    );
    // Without the agent's lights, no lights actions.
    assert_eq!(offered(false).count(), 10);
    assert_eq!(offered(true).count(), 13);
}

#[test]
fn every_command_has_a_level_and_a_short_label() {
    use Level::{Act, Edit, Show};
    let levels: Vec<_> = CATALOG.iter().map(|action| action.level).collect();
    assert_eq!(
        levels,
        [
            Act, Act, Edit, Edit, Edit, Show, Show, Show, Show, Act, Act, Act, Act
        ]
    );
    assert!(
        CATALOG
            .iter()
            .all(|action| action.short.chars().count() <= 24)
    );
}

#[test]
fn the_catalog_passes_the_cores_validator() {
    let catalog = catalog(&arguments("Clean"));
    assert_eq!(catalog.problem(), None);
    let read = Catalog::parse(catalog.encoded()).unwrap();
    assert_eq!(read, catalog);
    let ids: Vec<_> = read.commands.iter().map(|command| &command.id).collect();
    assert_eq!(
        ids,
        offered(false).map(|action| action.id).collect::<Vec<_>>()
    );
    assert!(
        read.commands
            .iter()
            .all(|command| command.run.is_none() && !command.offers_mcp())
    );
    let titles = |id: &str| -> Vec<String> {
        let command = read.commands.iter().find(|command| command.id == id);
        let arguments = command.unwrap().arguments.clone().unwrap();
        arguments
            .into_iter()
            .map(|argument| argument.title)
            .collect()
    };
    // A preset without a name shows its id.
    assert_eq!(titles("preset.select"), ["Clean", PRESETS[1]]);
    assert_eq!(titles("scene.select"), ["Pantalla"]);
    assert_eq!(
        titles("notes.capture"),
        ["Alternar", "Mantener para hablar"]
    );
}

#[test]
fn the_revision_follows_the_catalog() {
    let revision = |name: &str| catalog(&arguments(name)).revision;
    assert_eq!(revision("Clean"), revision("Clean"));
    assert_ne!(revision("Clean"), revision("Otro"));
}

#[cfg(windows)]
#[test]
fn the_factory_shortcuts_are_the_macs_with_ctrl() {
    let keys: Vec<_> = CATALOG
        .iter()
        .filter_map(|action| Some((action.id, action.keys?)))
        .collect();
    assert_eq!(
        keys,
        [
            ("recording.toggle", "Ctrl+Mayús+9"),
            ("scene.window.toggle", "Ctrl+Mayús+0"),
            ("notes.capture", "Ctrl+Mayús+8"),
        ]
    );
}

#[test]
fn scene_commands_follow_the_scene() {
    let mut context = context(RecordingState::Recording);
    context.scenes = vec!["pantalla".into(), "camara".into()];
    context.selected_scene = Some("camara".into());
    let offered: Vec<_> = context
        .arguments(&SELECT_SCENE)
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(offered, ["pantalla", "camara"]);
    let scene = |id| context.state("scene.select", Some(id));
    assert_eq!(scene("camara"), ActionState::Active);
    // Scenes change while recording.
    assert_eq!(scene("pantalla"), ActionState::Available);
    assert_eq!(scene("gone"), ActionState::Off);
    assert_eq!(
        context.state("scene.window.toggle", None),
        ActionState::Available
    );
    context.scene_window_open = true;
    assert_eq!(
        context.state("scene.window.toggle", None),
        ActionState::Active
    );
    // No PiP in this scene, a hidden one, and one that shows.
    for (pip, toggle, corner) in [
        (None, ActionState::Off, ActionState::Off),
        (Some(false), ActionState::Available, ActionState::Off),
        (Some(true), ActionState::Active, ActionState::Available),
    ] {
        context.pip = pip;
        assert_eq!(context.state("scene.pip.toggle", None), toggle);
        assert_eq!(context.state("scene.pip.corner.next", None), corner);
    }
}

#[test]
fn states_follow_the_recording() {
    let state = |recording, id| context(recording).state(id, None);
    let toggle = |recording| state(recording, "recording.toggle");
    assert_eq!(toggle(RecordingState::Idle), ActionState::Available);
    assert_eq!(toggle(RecordingState::Recording), ActionState::Active);
    for busy in [
        RecordingState::Countdown,
        RecordingState::Preparing,
        RecordingState::Stopping,
    ] {
        assert_eq!(toggle(busy), ActionState::Warning);
    }
    let mut other = context(RecordingState::Idle);
    // Low space: the button flashes until the second press.
    other.confirming = true;
    assert_eq!(other.state("recording.toggle", None), ActionState::Warning);
    other.can_record = false;
    assert_eq!(other.state("recording.toggle", None), ActionState::Off);
    let marker = |recording| state(recording, "recording.marker");
    assert_eq!(marker(RecordingState::Idle), ActionState::Off);
    assert_eq!(marker(RecordingState::Recording), ActionState::Available);
    assert_eq!(
        state(RecordingState::Idle, "unknown.action"),
        ActionState::Off
    );
}

#[test]
fn presets_light_as_a_group() {
    use ActionState::{Active, Available, Off};
    let states = |recording| {
        let mut context = context(recording);
        context.selected_preset = Some(preset(1));
        PRESETS.map(|id| context.state(SELECT_PRESET.id, Some(id)))
    };
    assert_eq!(states(RecordingState::Idle), [Available, Active, Available]);
    // Recording: only the chosen one stays lit, the others cannot be chosen.
    assert_eq!(states(RecordingState::Recording), [Off, Active, Off]);
    let deleted = Uuid::random().unwrap();
    let idle = context(RecordingState::Idle);
    assert_eq!(idle.state(SELECT_PRESET.id, Some(deleted.as_str())), Off);
}

#[test]
fn the_note_command_and_its_states() {
    let action = find("notes.capture").unwrap();
    assert_eq!(action, &CAPTURE_NOTE);
    assert!(action.level == Level::Act && action.momentary);
    let mut context = context(RecordingState::Idle);
    let offered: Vec<_> = context.arguments(action).into_iter().flatten().collect();
    assert_eq!(offered, ["toggle", "hold"]);
    for (notes, state) in [
        (NotesState::Unavailable, ActionState::Off),
        (NotesState::Idle, ActionState::Available),
        (NotesState::Capturing(NoteMode::Hold), ActionState::Active),
        (NotesState::Saving, ActionState::Warning),
    ] {
        context.notes = notes;
        assert_eq!(context.state(action.id, Some("toggle")), state);
        assert_eq!(context.state(action.id, Some("nope")), ActionState::Off);
    }
}
