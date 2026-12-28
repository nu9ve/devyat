//! The cases of ModifierEventTests.swift, the shared fixture, and Windows' modifiers.

use stalker_events::*;
use stalker_session::Real;

/// Written by hand for the consumer of the held-key gesture: Tests/Fixtures/modifier-hold/README.md.
const FIXTURE: &[u8] = include_bytes!("../../../Tests/Fixtures/modifier-hold/events.ndjson");

const CTRL: i64 = 59;
const SHIFT: i64 = 56;
const FN: i64 = 63;

fn mods(names: &[&str]) -> Modifiers {
    Modifiers::from_names(names)
}

fn names(event: &InputEvent) -> Vec<&str> {
    event
        .mods
        .as_ref()
        .unwrap()
        .iter()
        .map(String::as_str)
        .collect()
}

#[test]
fn control_function_hold_in_either_order_and_release() {
    for fn_first in [false, true] {
        let (first, second) = if fn_first { (FN, CTRL) } else { (CTRL, FN) };
        let name = |code| if code == FN { "fn" } else { "ctrl" };
        let mut state = ModifierState::new(Platform::Mac);
        let down = state.update(1, first, mods(&[name(first)])).unwrap();
        assert_eq!(down.phase.as_deref(), Some("down"));
        let both = state.update(2, second, mods(&["ctrl", "fn"])).unwrap();
        assert_eq!(names(&both), ["ctrl", "fn"]);
        assert_eq!(both.phase.as_deref(), Some("down"));
        // Release the first key; either release ends the chord immediately.
        let released = state.update(3, first, mods(&[name(second)])).unwrap();
        assert_eq!(names(&released), [name(second)]);
        assert_eq!(released.phase.as_deref(), Some("up"));
        let end = state.update(4, second, Modifiers::NONE).unwrap();
        assert!(names(&end).is_empty());
    }
}

#[test]
fn an_implicit_function_flag_cannot_start_a_hold_and_duplicates_are_ignored() {
    let mut state = ModifierState::new(Platform::Mac);
    let both = mods(&["ctrl", "fn"]);
    assert_eq!(names(&state.update(1, CTRL, both).unwrap()), ["ctrl"]);
    assert_eq!(state.update(2, CTRL, both), None);
    let function = state.update(3, FN, both).unwrap();
    assert_eq!(function.key.as_deref(), Some("fn"));
    // The Fn state comes from its own transitions, not from an unrelated snapshot.
    let shift = state.update(4, SHIFT, mods(&["ctrl", "shift"])).unwrap();
    assert_eq!(names(&shift), ["ctrl", "shift", "fn"]);
    // The recorder starts again at every gap.
    state = ModifierState::new(Platform::Mac);
    assert_eq!(names(&state.update(5, CTRL, both).unwrap()), ["ctrl"]);
}

#[test]
fn snapshots_round_trip_with_their_anchor_and_an_empty_release() {
    let mut state = ModifierState::new(Platform::Mac);
    state.update(1, CTRL, mods(&["ctrl"]));
    let mut both = state.update(2, FN, mods(&["ctrl", "fn"])).unwrap();
    both.pt = Some([Real(50.0), Real(80.0)]);
    both.n = Some([Real(0.5), Real(0.8)]);
    both.track = Some("screen".into());
    let line = encode_event(&both).unwrap();
    assert_eq!(serde_json::from_slice::<InputEvent>(&line).unwrap(), both);
    state.update(3, CTRL, mods(&["fn"]));
    let release = state.update(4, FN, Modifiers::NONE).unwrap();
    let line = encode_event(&release).unwrap();
    let read: InputEvent = serde_json::from_slice(&line).unwrap();
    assert_eq!(read.mods, Some(Vec::new()));
}

#[test]
fn the_shared_fixture_reads_completely() {
    let contents = parse(FIXTURE).unwrap();
    assert_eq!(contents.skipped_lines, 0);
    assert_eq!(contents.events.len(), 14);
    assert_eq!(contents.header.platform(), Platform::Mac);
    let tracking = contents.header.modifier_tracking.as_deref();
    assert_eq!(tracking, Some(InputEventsHeader::PHYSICAL_FN));
}

#[test]
fn windows_snapshots_join_both_sides_and_never_have_fn() {
    let (left, right) = (0xA2, 0xA3);
    let mut state = ModifierState::new(Platform::Windows);
    let down = state.update(1, left, mods(&["ctrl"])).unwrap();
    assert_eq!((down.code, down.key.as_deref()), (Some(left), Some("ctrl")));
    assert_eq!(state.update(2, right, mods(&["ctrl"])), None);
    assert_eq!(state.update(3, left, mods(&["ctrl"])), None);
    let alt = state.update(4, 0xA4, mods(&["ctrl", "opt"])).unwrap();
    assert_eq!(names(&alt), ["ctrl", "opt"]);
    let win = state.update(5, 0x5B, mods(&["cmd", "fn"])).unwrap();
    assert_eq!(names(&win), ["cmd"]);
}

#[test]
fn alt_gr_leaves_out_the_control_windows_adds() {
    let held = |keys: &'static [i64]| move |vk| keys.contains(&vk);
    let (left_ctrl, right_ctrl, left_alt, right_alt) = (0xA2, 0xA3, 0xA4, 0xA5);

    let alt_gr = windows::modifiers(true, held(&[0xA2, 0xA5]));
    assert_eq!(alt_gr.names(), ["opt"]);
    assert!(alt_gr.alt_gr);
    // Without AltGr in the layout they are two keys.
    let us = windows::modifiers(false, held(&[0xA2, 0xA5]));
    assert_eq!(us.names(), ["ctrl", "opt"]);
    assert!(!us.alt_gr);
    let gesture = windows::modifiers(true, held(&[0xA2, 0xA4]));
    assert_eq!(gesture.names(), ["ctrl", "opt"]);

    assert!(windows::is_alt_gr_control(left_ctrl, 0x21D));
    assert!(!windows::is_alt_gr_control(left_ctrl, 0x1D));
    for code in [left_ctrl, right_ctrl, left_alt, right_alt] {
        assert!(is_modifier_code(Platform::Windows, code));
    }
}
