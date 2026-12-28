//! nüün's shared vectors, and the cases of `slugsAndDurationsMatchTheProducer` that they do not have.

use devyat_session::{MediaTime, SessionProject, Timestamp, naming};
use serde_json::Value;

const VECTORS: &str = include_str!("../../../Tests/Fixtures/naming/media-naming-vectors-v1.json");
/// America/Phoenix, the zone of the vectors, all year.
const PHOENIX: i32 = -7 * 3600;

fn cases<'a>(vectors: &'a Value, group: &str) -> &'a [Value] {
    let cases = vectors[group].as_array().unwrap();
    assert!(!cases.is_empty(), "{group}");
    cases
}

/// The vectors carry fractions of a second, which a manifest never has: names truncate them.
fn instant(text: &str) -> Timestamp {
    let whole = text.trim_end_matches('Z').split('.').next().unwrap();
    Timestamp::parse(&format!("{whole}Z")).unwrap()
}

#[test]
fn shared_vectors() {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    assert_eq!(vectors["time_zone"], "America/Phoenix");
    for (group, function) in [
        ("slug", naming::slug as fn(&str) -> Option<String>),
        ("tag", naming::tag),
    ] {
        for case in cases(&vectors, group) {
            let output = function(case["input"].as_str().unwrap());
            assert_eq!(
                output.as_deref(),
                case["output"].as_str(),
                "{group}: {case}"
            );
        }
    }
    for case in cases(&vectors, "duration") {
        let output = naming::duration(case["seconds"].as_f64());
        assert_eq!(output, case["output"].as_str().unwrap(), "{case}");
    }
    for case in cases(&vectors, "stamp") {
        let output = naming::stamp(instant(case["local"].as_str().unwrap()), 0);
        assert_eq!(output, case["output"].as_str().unwrap(), "{case}");
    }
    for case in cases(&vectors, "bundle_name") {
        // One case gives a fractional `value`; a `MediaTime` says the same in milliseconds.
        let duration = case["duration"].as_object().map(|time| {
            let seconds = time["value"].as_f64().unwrap() / time["timescale"].as_f64().unwrap();
            MediaTime::new((seconds * 1000.0) as i64, 1000)
        });
        let project = SessionProject::new(
            case["project"].as_str().unwrap(),
            case["country"].as_str().unwrap(),
        );
        let output = naming::bundle_name(
            case["producer"].as_str().unwrap_or("stalker"),
            instant(case["created_at"].as_str().unwrap()),
            duration,
            &project,
            PHOENIX,
            case["attempt"].as_u64().unwrap() as u32,
        );
        assert_eq!(output.as_deref(), case["output"].as_str(), "{case}");
    }
}

#[test]
fn cases_of_the_swift_tests() {
    for (input, output) in [
        ("  Árbol — ñu!  ", Some("ÁRBOL-ÑU")),
        ("clipper-tui-intro-01", Some("CLIPPER-TUI-INTRO-01")),
        ("_a_b_", Some("A-B")),
        ("buscando baches_con dron", Some("BUSCANDO-BACHES-CON-DRON")),
        ("a/../b", Some("A-B")),
        ("---", None),
    ] {
        assert_eq!(naming::tag(input).as_deref(), output, "{input:?}");
    }
    assert_eq!(naming::duration(Some(227.6182675)), "03-48");
    assert_eq!(naming::duration(Some(3725.0)), "62-05");
    assert_eq!(naming::duration(Some(f64::NAN)), "00-00");
    let name = naming::bundle_name(
        "devyat",
        Timestamp::from_unix(0).unwrap(),
        None,
        &SessionProject::new("mi_proyecto", "m_x"),
        0,
        1,
    );
    assert_eq!(
        name.as_deref(),
        Some("70JAN01-000000_DEVYAT_00-00_M-X-MI-PROYECTO[].devyat")
    );
}
