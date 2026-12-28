//! What a preset resolves to, with invented displays and windows.
#![cfg(windows)]

use stalker_capture::apps::AppIdentity;
use stalker_capture::code;
use stalker_capture::geometry::{PixelRect, PointRect};
use stalker_capture::sources::{CaptureItem, Display, Sources, Window};
use stalker_session::{CaptureMode, CaptureRegion, Real, RecordingPreset};

fn display(handle: isize, id: &str, pixels: PixelRect, points: PointRect, scale: f64) -> Display {
    Display {
        handle,
        id: id.to_owned(),
        name: format!("Monitor {handle}"),
        pixels,
        points,
        scale,
        is_primary: handle == 1,
    }
}

fn window(handle: isize, id: &str, title: &str) -> Window {
    Window {
        handle,
        title: title.to_owned(),
        app: AppIdentity {
            name: "Editor".to_owned(),
            id: id.to_owned(),
        },
        process: 40,
        pixels: PixelRect::new(150, 75, 1201, 901),
        points: PointRect {
            x: 100.0,
            y: 50.0,
            width: 1201.0 / 1.5,
            height: 901.0 / 1.5,
        },
        scale: 1.5,
    }
}

/// A 4K main display at 150 % and a Full HD one to its right.
fn sources() -> Sources {
    let first = PointRect {
        x: 0.0,
        y: 0.0,
        width: 2560.0,
        height: 1440.0,
    };
    let second = PointRect {
        x: 2560.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    Sources {
        displays: vec![
            display(1, "uno", PixelRect::new(0, 0, 3840, 2160), first, 1.5),
            display(2, "dos", PixelRect::new(3840, 0, 1920, 1080), second, 1.0),
        ],
        windows: vec![
            window(7, "editor.exe", "Notas"),
            window(8, "editor.exe", "Repetida"),
            window(9, "editor.exe", "Repetida"),
        ],
    }
}

fn preset(mode: CaptureMode) -> RecordingPreset {
    let mut preset = RecordingPreset::new("Prueba").unwrap();
    preset.capture_mode = mode;
    preset.maximum_dimension = 1920;
    preset
}

fn region(x: f64, y: f64, width: f64, height: f64) -> CaptureRegion {
    CaptureRegion {
        x: Real(x),
        y: Real(y),
        width: Real(width),
        height: Real(height),
    }
}

#[test]
fn a_new_preset_records_the_main_display() {
    let resolution = sources()
        .resolve(&preset(CaptureMode::Display), false)
        .unwrap();
    assert_eq!(resolution.label, "display:uno");
    assert_eq!(resolution.main_display.id, "uno");
    let [screen] = resolution.screens.as_slice() else {
        panic!("una sola pantalla");
    };
    assert_eq!(screen.item, CaptureItem::Display(1));
    assert_eq!(screen.crop, None);
    assert_eq!((screen.screen.width, screen.screen.height), (1920, 1080));
    assert_eq!(screen.screen.label, "Monitor 1");
    let geometry = &screen.screen.geometry;
    assert_eq!(geometry.display_uuid.as_deref(), Some("uno"));
    assert_eq!((geometry.width.0, geometry.height.0), (2560.0, 1440.0));
    assert_eq!(geometry.point_pixel_scale.0, 1.5);
}

#[test]
fn additional_displays_follow_without_repeating() {
    let mut preset = preset(CaptureMode::Display);
    preset.additional_display_uuids = ["uno", "dos", "dos"].map(str::to_owned).to_vec();
    let resolution = sources().resolve(&preset, false).unwrap();
    let items: Vec<CaptureItem> = resolution
        .screens
        .iter()
        .map(|screen| screen.item)
        .collect();
    assert_eq!(items, [CaptureItem::Display(1), CaptureItem::Display(2)]);
    assert_eq!(resolution.screens[1].screen.geometry.x.0, 2560.0);
    // The preview shows only the primary.
    let shown = sources().resolve(&preset, true).unwrap();
    assert_eq!(shown.screens.len(), 1);
}

#[test]
fn a_disconnected_display_is_not_replaced_by_another() {
    let mut absent = preset(CaptureMode::Display);
    absent.display_uuid = Some("tres".to_owned());
    let error = sources().resolve(&absent, false).unwrap_err();
    assert_eq!(error.code, code::CAPTURE);
    assert_eq!(
        error.message,
        "Una pantalla del preset no está conectada. Selecciona otra explícitamente."
    );
    let error = Sources::default()
        .resolve(&preset(CaptureMode::Display), false)
        .unwrap_err();
    assert_eq!(error.message, "No se encontró la pantalla principal.");
}

#[test]
fn a_region_is_measured_in_points_and_cut_in_pixels() {
    let mut preset = preset(CaptureMode::Region);
    preset.region = region(100.0, 50.0, 800.0, 600.0);
    let resolution = sources().resolve(&preset, false).unwrap();
    let screen = &resolution.screens[0];
    assert_eq!(screen.crop, Some(PixelRect::new(150, 75, 1200, 900)));
    assert_eq!(screen.bounds, PixelRect::new(150, 75, 1200, 900));
    assert_eq!((screen.screen.width, screen.screen.height), (1200, 900));
    assert_eq!(screen.screen.label, "Monitor 1 · región");
    assert_eq!(screen.screen.geometry.x.0, 100.0);
    assert_eq!(screen.screen.geometry.width.0, 800.0);
    assert_eq!(resolution.label, "display:uno");
    // The preview shows its whole display.
    assert_eq!(
        sources().resolve(&preset, true).unwrap().screens[0].crop,
        None
    );
}

#[test]
fn a_region_of_another_display_keeps_its_place_on_the_desktop() {
    let mut preset = preset(CaptureMode::Region);
    preset.display_uuid = Some("dos".to_owned());
    preset.region = region(20.0, 30.0, 640.0, 360.0);
    let resolution = sources().resolve(&preset, false).unwrap();
    let screen = &resolution.screens[0];
    assert_eq!(screen.bounds, PixelRect::new(3860, 30, 640, 360));
    assert_eq!(screen.screen.geometry.x.0, 2580.0);
}

#[test]
fn a_region_outside_its_display_is_an_error() {
    let mut preset = preset(CaptureMode::Region);
    preset.region = region(2000.0, 0.0, 800.0, 600.0);
    let error = sources().resolve(&preset, false).unwrap_err();
    assert_eq!(error.code, code::INVALID_CONFIGURATION);
    assert_eq!(
        error.message,
        "La región está fuera de los límites de la pantalla elegida."
    );
    // A rounded point past the edge is still the edge.
    preset.region = region(0.0, 0.0, 2560.4, 1440.0);
    let resolution = sources().resolve(&preset, false).unwrap();
    assert_eq!(resolution.screens[0].bounds.width, 3840);
}

#[test]
fn a_window_is_found_by_app_and_title() {
    let mut preset = preset(CaptureMode::Window);
    preset.window_application_bundle_id = Some("editor.exe".to_owned());
    preset.window_title = Some("Notas".to_owned());
    let resolution = sources().resolve(&preset, false).unwrap();
    assert_eq!(resolution.label, "window:editor.exe — Notas");
    let screen = &resolution.screens[0];
    assert_eq!(screen.item, CaptureItem::Window(7));
    assert_eq!(screen.screen.label, "Editor — Notas");
    assert_eq!((screen.screen.width, screen.screen.height), (1200, 900));
    assert_eq!(screen.screen.geometry.display_uuid, None);
}

#[test]
fn a_missing_or_repeated_window_asks_for_another() {
    let mut preset = preset(CaptureMode::Window);
    preset.window_application_bundle_id = Some("editor.exe".to_owned());
    for title in [Some("Repetida"), Some("Cerrada"), None] {
        preset.window_title = title.map(str::to_owned);
        let error = sources().resolve(&preset, false).unwrap_err();
        assert_eq!(
            error.message,
            "La ventana guardada no está disponible o es ambigua. Selecciona una ventana nuevamente."
        );
    }
}

#[test]
fn labels_and_apps_are_ready_for_the_list() {
    let sources = sources();
    assert_eq!(
        sources.displays[0].label(),
        "Monitor 1 · 2560 × 1440 pt · principal"
    );
    assert_eq!(sources.displays[1].label(), "Monitor 2 · 1920 × 1080 pt");
    assert_eq!(sources.windows[0].label(), "Editor — Notas");
    assert_eq!(sources.apps().len(), 1);
}

/// Lists what this PC has. It captures nothing.
#[test]
#[ignore = "mira las pantallas y ventanas reales"]
fn this_pc_has_a_main_display() {
    let sources = Sources::current();
    for display in &sources.displays {
        println!("{} [{}] {:?}", display.label(), display.id, display.pixels);
    }
    for window in &sources.windows {
        println!("{} [{}] {:?}", window.label(), window.app.id, window.pixels);
    }
    let main = sources.main_display().unwrap();
    assert!(main.is_primary);
    assert_eq!((main.points.x, main.points.y), (0.0, 0.0));
}
