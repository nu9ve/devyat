//! `scenes.json`, the live state and the layout: the cases of SceneTests.swift (without the compositor and the
//! camera) and SceneStoreTests.swift.

use serde_json::{Value, json};
use stalker_scene::*;
use std::collections::HashMap;
use std::fs;
use tempfile::tempdir;

fn screen() -> SceneSourceRef {
    SceneSourceRef::Screen { display: None }
}

fn camera(id: Option<&str>) -> SceneSourceRef {
    SceneSourceRef::Camera {
        unique_id: id.map(Into::into),
    }
}

fn pip_layer() -> SceneLayer {
    SceneLayer {
        rect: SceneRect::new(0.72, 0.70, 0.25, 0.25),
        role: Some(Role::Pip),
        radius: 0.1,
        mirror: true,
        ..SceneLayer::new(camera(None))
    }
}

fn pip_scene() -> ScenePreset {
    let layers = vec![SceneLayer::new(screen()), pip_layer()];
    ScenePreset {
        transition: SceneTransition::fade(250),
        ..ScenePreset::new("pantalla-pip", "Pantalla + PiP", layers)
    }
}

fn camera_scene() -> ScenePreset {
    let layers = vec![SceneLayer::new(camera(Some("abc")))];
    ScenePreset::new("camara", "Cámara", layers)
}

fn document() -> SceneDocument {
    SceneDocument::new(vec![pip_scene(), camera_scene()])
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() < tolerance
}

#[test]
fn the_design_example_decodes() {
    let bytes = br#"
        {"schemaVersion": 1, "scenes": [
          {"id": "pantalla-pip", "name": "Pantalla + PiP", "size": [1920, 1080],
           "layers": [
             {"source": {"screen": {}}, "rect": [0, 0, 1, 1], "fit": "fill"},
             {"source": {"camera": {"uniqueID": "cam-1"}}, "rect": [0.72, 0.70, 0.25, 0.25], "role": "pip", "radius": 0.02, "mirror": true}
           ],
           "transition": {"kind": "fade", "ms": 250}}
        ]}"#;
    let decoded = SceneDocument::decode(bytes).unwrap();
    let scene = decoded.scene("pantalla-pip").unwrap();
    assert_eq!(scene.layers[0].source, screen());
    assert_eq!(scene.layers[0].fit, Fit::Fill);
    assert_eq!(scene.layers[1].source, camera(Some("cam-1")));
    assert!(scene.layers[1].is_pip() && scene.layers[1].mirror);
    assert_eq!(scene.transition, SceneTransition::fade(250));
    assert_eq!(scene.canvas(), Size::new(1920.0, 1080.0));
    assert_eq!(SceneDocument::decode(&decoded.encode()).unwrap(), decoded);
}

#[test]
fn bad_documents_say_why() {
    let problem = |change: fn(&mut SceneDocument)| {
        let mut copy = document();
        change(&mut copy);
        copy.validate().err()
    };
    let pip = || "pantalla-pip".to_owned();
    assert_eq!(problem(|_| {}), None);
    assert_eq!(problem(|d| d.scenes.clear()), Some(Problem::Empty));
    assert_eq!(
        problem(|d| d.scenes[0].id = "Con Mayúsculas".into()),
        Some(Problem::BadId("Con Mayúsculas".into()))
    );
    assert_eq!(
        problem(|d| d.scenes[1].id = "pantalla-pip".into()),
        Some(Problem::DuplicateId(pip()))
    );
    assert_eq!(
        problem(|d| d.scenes[0].layers[1].rect = SceneRect::new(0.9, 0.9, 0.25, 0.25)),
        Some(Problem::BadRect(pip()))
    );
    assert_eq!(
        problem(|d| d.scenes[0].layers[1].radius = 0.8),
        Some(Problem::BadValue(pip()))
    );
    assert_eq!(
        problem(|d| d.scenes[0].size = vec![100, 100]),
        Some(Problem::BadSize(pip()))
    );
    assert_eq!(
        problem(|d| d.scenes[0].layers.push(pip_layer())),
        Some(Problem::TwoPips(pip()))
    );
    assert_eq!(
        problem(|d| {
            d.scenes[0].lights = Some(SceneLights {
                look: "Cálido".into(),
                transition: None,
            });
        }),
        Some(Problem::BadLights(pip()))
    );
    assert_eq!(
        SceneDocument::decode(br#"{"schemaVersion": 2, "scenes": []}"#),
        Err(Problem::UnsupportedVersion(2))
    );
    for unreadable in [
        "{",
        "[]",
        r#"{"scenes": []}"#,
        r#"{"schemaVersion":1,"scenes":[{"id":"a","name":"A","layers":[{"source":{}}]}]}"#,
        r#"{"schemaVersion":1,"scenes":[{"id":"a","name":"A","layers":[{"source":{"screen":{},"camera":{}}}]}]}"#,
        r#"{"schemaVersion":1,"scenes":[{"id":"a","name":"A","layers":[{"source":{"screen":{}},"fit":"otro"}]}]}"#,
    ] {
        let problem = SceneDocument::decode(unreadable.as_bytes()).unwrap_err();
        assert!(matches!(problem, Problem::Unreadable(_)), "{unreadable}");
    }
}

#[test]
fn a_circle_is_square_on_its_corner_and_round_trips() {
    let mut scene = ScenePreset::new(
        "p",
        "P",
        vec![
            SceneLayer::new(screen()),
            SceneLayer {
                mask: Mask::Circle,
                feather: 0.1,
                shadow: 0.5,
                radius: 0.0,
                mirror: false,
                ..pip_layer()
            },
        ],
    );
    let layout = SceneLayout::new(&scene, &SceneState::new("p"), &HashMap::new());
    let pip = layout.placements.last().unwrap();
    assert_eq!(pip.destination.width, pip.destination.height);
    // Against its corner.
    assert!(close(pip.destination.max_x(), 0.97 * 1920.0, 0.5));
    assert!(close(pip.destination.max_y(), 0.95 * 1080.0, 0.5));
    assert_eq!((pip.radius, pip.feather, pip.shadow), (0.5, 0.1, 0.5));
    let document = SceneDocument::new(vec![scene.clone()]);
    assert_eq!(SceneDocument::decode(&document.encode()), Ok(document));
    scene.layers[1].feather = 0.6;
    let bad = SceneDocument::new(vec![scene]);
    assert_eq!(bad.validate(), Err(Problem::BadValue("p".into())));
}

#[test]
fn a_layer_without_the_new_fields_reads_as_before() {
    let bytes = br#"{"schemaVersion":1,"scenes":[{"id":"a","name":"A","layers":[{"source":{"camera":{}},"radius":0.1}]}]}"#;
    let document = SceneDocument::decode(bytes).unwrap();
    let layer = &document.scenes[0].layers[0];
    assert_eq!(layer.mask, Mask::Rect);
    assert_eq!((layer.feather, layer.shadow, layer.radius), (0.0, 0.0, 0.1));
    // Defaults are not written.
    let expected =
        json!({"source": {"camera": {}}, "rect": [0, 0, 1, 1], "fit": "fill", "radius": 0.1});
    assert_eq!(layer.json(), expected);
}

#[test]
fn unknown_fields_survive_a_save_at_every_level() {
    let original = json!({
        "schemaVersion": 1, "nota": {"de": "persona"},
        "scenes": [{
            "id": "a", "name": "A", "size": [1280, 720], "etiqueta": 7,
            "layers": [{
                "source": {"camera": {"uniqueID": "x", "formato": "4k"}, "modo": "nuevo"},
                "rect": [0, 0, 1, 1], "fit": "fill", "tinte": [0.5, 1]
            }],
            "transition": {"kind": "fade", "ms": 250, "curva": "suave"},
            "lights": {"look": "calido", "zona": "sala"}
        }]
    });
    let mut document = SceneDocument::decode(original.to_string().as_bytes()).unwrap();
    let saved: Value = serde_json::from_slice(&document.encode()).unwrap();
    assert_eq!(saved, original);

    // What belonged to the camera and to the lights goes with them.
    document.scenes[0].layers[0].source = screen();
    document.scenes[0].lights = None;
    let saved: Value = serde_json::from_slice(&document.encode()).unwrap();
    let scene = &saved["scenes"][0];
    let source = json!({"screen": {}, "modo": "nuevo"});
    assert_eq!(scene["layers"][0]["source"], source);
    assert_eq!(scene.get("lights"), None);
    assert_eq!(scene["transition"]["curva"], "suave");
}

#[test]
fn the_look_of_a_scene_is_an_argument() {
    let mut lights = SceneLights {
        look: "calido".into(),
        transition: None,
    };
    assert_eq!(lights.argument(), "calido");
    lights.transition = Some("slow".into());
    assert_eq!(lights.argument(), "calido/slow");
}

#[test]
fn changes_give_their_outcome() {
    use SceneChange::{NextCorner, Select, TogglePip};
    let document = document();
    let mut state = SceneState::new("pantalla-pip");
    let mut apply = |change| state.apply(&change, &document);
    let pip = |visible, corner| Some(SceneOutcome::Pip { visible, corner });
    let scene = |id: &str, transition| {
        Some(SceneOutcome::Scene {
            id: id.into(),
            transition,
        })
    };
    // The same scene: nothing to log.
    assert_eq!(apply(Select("pantalla-pip".into())), None);
    assert_eq!(apply(Select("missing".into())), None);
    assert_eq!(apply(TogglePip), pip(false, SceneCorner::BottomRight));
    // Clockwise, and it shows again.
    assert_eq!(apply(NextCorner), pip(true, SceneCorner::BottomLeft));
    assert_eq!(apply(NextCorner), pip(true, SceneCorner::TopLeft));
    let cut = scene("camara", SceneTransition::CUT);
    assert_eq!(apply(Select("camara".into())), cut);
    // The camera scene has no PiP.
    assert_eq!(apply(TogglePip), None);
    let fade = scene("pantalla-pip", SceneTransition::fade(250));
    assert_eq!(apply(Select("pantalla-pip".into())), fade);
}

#[test]
fn a_removed_scene_falls_back_to_the_first() {
    let resolved = |id| SceneState::new(id).resolved(&document()).scene;
    assert_eq!(resolved("gone"), "pantalla-pip");
    assert_eq!(resolved("camara"), "camara");
}

#[test]
fn fill_crops_and_fit_letterboxes() {
    // 2:1 into 16:9.
    let sizes = HashMap::from([(camera(Some("abc")), Size::new(2000.0, 1000.0))]);
    let state = SceneState::new("camara");
    let fill = SceneLayout::new(&camera_scene(), &state, &sizes).placements[0].clone();
    assert_eq!(fill.destination, Rect::new(0.0, 0.0, 1920.0, 1080.0));
    assert!(close(fill.crop.width, (16.0 / 9.0) / 2.0, 1e-9));
    assert!(close(fill.crop.mid_x(), 0.5, 1e-9));
    assert_eq!(fill.crop.height, 1.0);
    let mut scene = camera_scene();
    scene.layers[0].fit = Fit::Fit;
    let letterbox = SceneLayout::new(&scene, &state, &sizes).placements[0].clone();
    assert_eq!(letterbox.crop, Rect::new(0.0, 0.0, 1.0, 1.0));
    let content = letterbox.content;
    assert_eq!((content.width, content.height), (1920.0, 960.0));
    assert_eq!(content.mid_y(), 540.0);
}

#[test]
fn the_pip_hides_and_moves_with_an_even_margin() {
    let mut state = SceneState::new("pantalla-pip");
    state.pip_visible = false;
    let hidden = SceneLayout::new(&pip_scene(), &state, &HashMap::new());
    assert_eq!(hidden.placements.len(), 1);
    state.pip_visible = true;
    state.pip_corner = Some(SceneCorner::TopLeft);
    let moved = SceneLayout::new(&pip_scene(), &state, &HashMap::new());
    let pip = moved.placements.last().unwrap();
    // 3 % of the shorter side (1080 px) on both axes.
    assert!(close(pip.destination.x, 32.4, 1e-6));
    assert!(close(pip.destination.y, 32.4, 1e-6));
    assert_eq!(pip.destination.width, 480.0);
    assert!(pip.mirror);
    assert_eq!(pip.radius, 0.1);
    let corner = SceneLayout::corner_of(SceneRect::new(0.72, 0.70, 0.25, 0.25));
    assert_eq!(corner, SceneCorner::BottomRight);
}

#[test]
fn the_defaults_are_valid_and_written_only_once() {
    let defaults = SceneStore::defaults();
    defaults.validate().unwrap();
    let ids: Vec<_> = defaults
        .scenes
        .iter()
        .map(|scene| scene.id.as_str())
        .collect();
    assert_eq!(ids, ["pantalla", "pantalla-pip", "camara"]);
    let folder = tempdir().unwrap();
    let store = SceneStore::new(folder.path());
    assert_eq!(store.load(), Loaded::Scenes(SceneStore::defaults()));
    assert!(store.write_defaults_if_missing().unwrap());
    assert!(!store.write_defaults_if_missing().unwrap());
    assert_eq!(store.load(), Loaded::Scenes(SceneStore::defaults()));
}

#[test]
fn an_unreadable_file_is_kept_and_the_defaults_run() {
    let folder = tempdir().unwrap();
    let store = SceneStore::new(folder.path());
    let future = br#"{"schemaVersion": 9, "scenes": []}"#;
    fs::write(store.path(), future).unwrap();
    let loaded = store.load();
    assert_eq!(loaded.document(), &SceneStore::defaults());
    assert_eq!(loaded.problem(), Some("Versión de escenas 9 no admitida."));
    assert!(!store.write_defaults_if_missing().unwrap());
    let error = store.save(&document()).unwrap_err();
    assert_eq!(error.code, code::INVALID_SCENES);
    assert_eq!(fs::read(store.path()).unwrap(), future);
}

#[test]
fn a_save_writes_valid_scenes_as_the_mac_does() {
    let folder = tempdir().unwrap();
    let store = SceneStore::new(&folder.path().join("Stalker"));
    store.save(&document()).unwrap();
    assert_eq!(store.load(), Loaded::Scenes(document()));
    let text = fs::read_to_string(store.path()).unwrap();
    assert!(text.starts_with("{\n  \"scenes\" : [\n    {\n      \"id\" : \"pantalla-pip\",\n"));
    assert!(text.ends_with("\n  ],\n  \"schemaVersion\" : 1\n}"));
    assert!(text.contains("\"screen\" : {\n\n            }"));
    let error = store.save(&SceneDocument::new(Vec::new())).unwrap_err();
    assert_eq!(error.message, "No hay escenas.");
    assert_eq!(store.load(), Loaded::Scenes(document()));
}
