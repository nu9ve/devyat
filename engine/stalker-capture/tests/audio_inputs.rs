//! Which microphone a preset means.
#![cfg(windows)]

use stalker_capture::audio::code::NO_MICROPHONE;
use stalker_capture::audio::devices::{AudioInput, AudioInputs, InputChoice};

fn input(id: &str) -> AudioInput {
    AudioInput {
        id: id.to_owned(),
        name: format!("Micrófono {id}"),
        format: None,
    }
}

fn inputs(default_id: Option<&str>) -> AudioInputs {
    AudioInputs {
        list: vec![input("uno"), input("dos")],
        default_id: default_id.map(str::to_owned),
    }
}

#[test]
fn a_recording_never_changes_the_chosen_input_in_silence() {
    let inputs = inputs(Some("dos"));
    assert_eq!(inputs.for_recording(Some("uno")).unwrap().id, "uno");
    assert_eq!(inputs.for_recording(None).unwrap().id, "dos");
    let error = inputs.for_recording(Some("tres")).unwrap_err();
    assert_eq!(error.code, NO_MICROPHONE);
    assert!(error.message.contains("Selecciona otro explícitamente"));
    let error = AudioInputs::default().for_recording(None).unwrap_err();
    assert_eq!(error.message, "No hay micrófono conectado.");
}

#[test]
fn a_note_takes_the_one_of_the_system_and_says_it() {
    let inputs = inputs(Some("dos"));
    let of = |id| {
        let chosen = inputs.or_default(id).unwrap();
        (chosen.input.id.as_str(), chosen.fell_back)
    };
    assert_eq!(of(Some("uno")), ("uno", false));
    assert_eq!(of(None), ("dos", false));
    assert_eq!(of(Some("tres")), ("dos", true));
    assert!(AudioInputs::default().or_default(Some("uno")).is_none());
}

#[test]
fn a_preset_without_an_input_follows_the_system() {
    assert_eq!(InputChoice::from(None), InputChoice::Default);
    assert_eq!(
        InputChoice::from(Some("uno")),
        InputChoice::Device("uno".into())
    );
}
