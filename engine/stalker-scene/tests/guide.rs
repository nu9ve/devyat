//! The camera guide: the cases of CameraGuideTests.swift, with Clipper's own numbers.

use serde_json::Value;
use stalker_scene::*;

const HD: Size = Size::new(1920.0, 1080.0);

fn hd(layout: GuideLayout, corner: GuideCorner) -> CameraGuide {
    CameraGuide {
        layout,
        corner,
        canvas: GuideCanvas::Hd1080p,
        ..CameraGuide::default()
    }
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() < tolerance
}

fn compose(guide: &CameraGuide, screen: Size) -> Composition {
    guide.composition(screen, CameraGuide::CAMERA_ASPECT)
}

fn line(guide: &CameraGuide, t: i64) -> Value {
    serde_json::from_slice(&guide.event(t, HD, Source::Overlay).line()).unwrap()
}

/// Clipper's worked example (multicam_manifest/geometry.rs): 1920 × 1080 in hd_1080p, 3:4 m.
#[test]
fn matches_clippers_legacy_pip() {
    let mut guide = hd(GuideLayout::Pip, GuideCorner::TopRight);
    let expected = Rect::new(1499.0, 101.0, 344.0, 460.0);
    assert_eq!(guide.pip_rect(1920, 1080), expected);
    guide.corner = GuideCorner::BottomRight;
    let expected = Rect::new(1499.0, 519.0, 344.0, 460.0);
    assert_eq!(guide.pip_rect(1920, 1080), expected);
    guide.corner = GuideCorner::TopLeft;
    assert_eq!(guide.pip_rect(1920, 1080).x, 77.0);
}

/// Each aspect and size takes Clipper's height table, scaled by the canvas.
#[test]
fn sizes_follow_clippers_table() {
    let wide = CameraGuide {
        aspect: GuideAspect::Wide,
        size: GuideSize::Xl,
        canvas: GuideCanvas::Hd43,
        ..CameraGuide::default()
    };
    let size = wide.pip_rect(1440, 1080).size();
    assert_eq!(size, Size::new(674.0, 380.0));
    let square = CameraGuide {
        aspect: GuideAspect::Square,
        size: GuideSize::S,
        ..CameraGuide::default()
    };
    let size = square.pip_rect(2880, 1800).size();
    assert_eq!(size, Size::new(500.0, 500.0));
}

/// With the screen's own frame the guide is the PiP itself; in another shape the screen is contained.
#[test]
fn sits_over_the_recorded_screen() {
    let own = CameraGuide::default().frame(HD);
    assert!(close(own.x, 1499.0 / 1920.0, 0.0001));
    assert!(close(own.y, 89.0 / 1080.0, 0.0001));
    // A 16:10 screen in a 16:9 edit: bands at the sides; the right corner passes the screen's edge.
    let guide = hd(GuideLayout::Pip, GuideCorner::TopRight);
    let laptop = guide.frame(Size::new(2880.0, 1800.0));
    assert!(laptop.max_x() > 1.0);
    assert!(close(laptop.y, 101.0 / 1080.0, 0.0001));
    // The frame is the PiP's even while another layout is chosen.
    let rail = hd(GuideLayout::CineRail, GuideCorner::TopRight);
    assert_eq!(rail.frame(HD), guide.frame(HD));
}

#[test]
fn the_radius_is_a_fraction_of_the_screens_height() {
    let guide = hd(GuideLayout::Pip, GuideCorner::TopRight);
    assert!(close(guide.radius_fraction(HD), 16.0 / 1080.0, 1e-9));
    assert_eq!(guide.radius_fraction(Size::default()), 0.0);
}

#[test]
fn a_dragged_guide_lands_on_the_nearest_corner() {
    assert_eq!(GuideCorner::nearest(0.2, 0.1), GuideCorner::TopLeft);
    assert_eq!(GuideCorner::nearest(0.9, 0.2), GuideCorner::TopRight);
    assert_eq!(GuideCorner::nearest(0.1, 0.8), GuideCorner::BottomLeft);
    assert_eq!(GuideCorner::nearest(0.7, 0.9), GuideCorner::BottomRight);
}

/// The line Clipper reads: its own field names and values, and the rectangle over the screen.
#[test]
fn the_line_uses_clippers_names() {
    let guide = CameraGuide {
        corner: GuideCorner::BottomLeft,
        aspect: GuideAspect::Square,
        size: GuideSize::L,
        ..CameraGuide::default()
    };
    let line = line(&guide, 1_500_000);
    assert_eq!(line["type"], "pip_layout");
    assert_eq!(line["t"], 1_500_000);
    assert_eq!(line["source"], "overlay");
    assert_eq!(line["track"], "screen");
    assert_eq!(line["pip_position"], "bottom_left");
    assert_eq!(line["pip_aspect"], "1:1");
    assert_eq!(line["pip_size"], "l");
    assert_eq!(line["pip_radius"], 16);
    assert_eq!(line["canvas"], "source");
    assert_eq!(line["visible"], true);
    assert_eq!(line["rect"].as_array().unwrap().len(), 4);
}

/// The rectangle of a real recording.
#[test]
fn the_default_line_is_the_one_the_mac_wrote() {
    let event = CameraGuide::default().event(0, HD, Source::Recording);
    let text = String::from_utf8(event.line()).unwrap();
    assert_eq!(
        text,
        concat!(
            r#"{"canvas":"source","layout":"pip","pip_aspect":"3:4","pip_position":"top_right","pip_radius":16,"#,
            r#""pip_size":"m","rect":[0.7807,0.0824,0.1792,0.4259],"source":"recording","t":0,"track":"screen","#,
            r#""type":"pip_layout","visible":true}"#,
            "\n"
        )
    );
}

// 1.7: layouts and one line per gesture.

/// A guide kept before 1.7 has no `layout`: it is still a PiP, with what it had.
#[test]
fn a_guide_kept_before_layouts_is_a_pip() {
    let old =
        r#"{"corner":"bottom_left","aspect":"16:9","size":"xl","canvas":"hd_1080p","radius":16}"#;
    let guide: CameraGuide = serde_json::from_str(old).unwrap();
    let expected = CameraGuide {
        aspect: GuideAspect::Wide,
        size: GuideSize::Xl,
        ..hd(GuideLayout::Pip, GuideCorner::BottomLeft)
    };
    assert_eq!(guide, expected);
    let unknown = r#"{"layout":"grid","corner":"top_left"}"#;
    let guide: CameraGuide = serde_json::from_str(unknown).unwrap();
    assert_eq!(guide.layout, GuideLayout::Pip);
    assert_eq!(guide.corner, GuideCorner::TopLeft);
    let text = serde_json::to_string(&expected).unwrap();
    assert_eq!(
        serde_json::from_str::<CameraGuide>(&text).unwrap(),
        expected
    );
}

/// Clipper's `split_focus_pose` on 1920 × 1080: a third, 640 wide, and the screen in the rest with 32 px.
#[test]
fn split_focus_follows_clippers_pose() {
    let mut guide = hd(GuideLayout::SplitFocus, GuideCorner::TopLeft);
    let left = compose(&guide, HD);
    assert_eq!(left.camera, Some(Rect::new(0.0, 0.0, 640.0, 1080.0)));
    let screen = left.screen.unwrap();
    assert!(close(screen.x, 672.0, 0.5) && close(screen.width, 1216.0, 0.5));
    guide.corner = GuideCorner::BottomRight;
    let right = compose(&guide, HD);
    assert_eq!(right.camera, Some(Rect::new(1280.0, 0.0, 640.0, 1080.0)));
    guide.layout = GuideLayout::SplitEqual;
    assert_eq!(compose(&guide, HD).camera.unwrap().width, 960.0);
}

/// `cine_rail` and `diptych` put the camera on the side of `pip_position`, mirrored as Clipper does.
#[test]
fn side_layouts_mirror_with_the_corner() {
    let mut rail = hd(GuideLayout::CineRail, GuideCorner::TopLeft);
    let left = compose(&rail, HD).camera.unwrap();
    assert!(close(left.x, 67.2, 0.01) && close(left.width, 403.2, 0.01));
    rail.corner = GuideCorner::TopRight;
    let right = compose(&rail, HD).camera.unwrap();
    assert!(close(right.max_x(), 1920.0 - 67.2, 0.01));
    let diptych = compose(&hd(GuideLayout::Diptych, GuideCorner::BottomLeft), HD);
    assert!(diptych.screen.unwrap().x > diptych.camera.unwrap().max_x());
}

/// The card of the camera is the one on its side, and only on the right is it over the screen.
#[test]
fn doors_overlap_by_side() {
    let left = compose(&hd(GuideLayout::Doors, GuideCorner::TopLeft), HD);
    assert!(!left.camera_on_top);
    assert!(left.camera.unwrap().x < left.screen.unwrap().x);
    let right = compose(&hd(GuideLayout::Doors, GuideCorner::TopRight), HD);
    assert!(right.camera_on_top);
    assert!(right.camera.unwrap().x > right.screen.unwrap().x);
}

/// Only the screen, or only the camera: Clipper's `fullscreen`, with the primary.
#[test]
fn fullscreen_layouts_show_one_of_them() {
    let screen = Size::new(2880.0, 1800.0);
    let with = |layout| CameraGuide {
        layout,
        ..CameraGuide::default()
    };
    let only = compose(&with(GuideLayout::Screen), screen);
    assert!(only.camera.is_none() && only.screen.is_some());
    let camera = compose(&with(GuideLayout::Camera), screen);
    assert_eq!(camera.screen, None);
    assert_eq!(camera.camera, Some(Rect::new(0.0, 0.0, 2880.0, 1800.0)));
    assert_eq!(with(GuideLayout::Camera).camera_over_screen(screen), None);
}

/// On a portrait frame Clipper draws only the PiP and full screen.
#[test]
fn portrait_frames_offer_only_what_clipper_draws() {
    assert_eq!(
        GuideLayout::available(1080, 1920),
        [GuideLayout::Pip, GuideLayout::Screen, GuideLayout::Camera]
    );
    assert_eq!(GuideLayout::available(1920, 1080), GuideLayout::ALL);
}

/// The 1.7 line: `layout` with Clipper's name, `primary` and `visible` for full screen, `rect` only with both.
#[test]
fn the_line_carries_the_layout() {
    let with = |layout| {
        let guide = CameraGuide {
            layout,
            ..CameraGuide::default()
        };
        line(&guide, 10)
    };
    let pip = with(GuideLayout::Pip);
    assert_eq!(pip["layout"], "pip");
    assert_eq!(pip.get("primary"), None);
    assert_eq!(pip["visible"], true);
    let split = with(GuideLayout::SplitFocus);
    assert_eq!(split["layout"], "split_focus");
    assert_eq!(split["pip_position"], "top_right");
    assert_eq!(split["rect"].as_array().unwrap().len(), 4);
    let screen = with(GuideLayout::Screen);
    assert_eq!(screen["layout"], "fullscreen");
    assert_eq!(screen["primary"], "screen");
    assert_eq!(screen["visible"], false);
    assert_eq!(screen.get("rect"), None);
    let camera = with(GuideLayout::Camera);
    assert_eq!(camera["layout"], "fullscreen");
    assert_eq!(camera["primary"], "camera");
    assert_eq!(camera["visible"], true);
    let early = CameraGuide::default().event(-5, HD, Source::Overlay);
    assert_eq!(early.t, 0);
}

/// One line per gesture: the first waits until the guide holds still and keeps the start's time; changes closer
/// than 300 ms are one line, the last, with the time it landed; going back to what was written writes nothing.
#[test]
fn the_settler_writes_one_line_per_gesture() {
    let at_corner = |corner| CameraGuide {
        corner,
        ..CameraGuide::default()
    };
    let large = CameraGuide {
        size: GuideSize::Xl,
        ..at_corner(GuideCorner::BottomRight)
    };
    let mut settler = CameraGuideSettler::default();
    settler.propose(at_corner(GuideCorner::TopLeft), 0.0);
    assert_eq!(settler.pending(), None); // Not recording: nothing.
    settler.begin(CameraGuide::default(), 10.0);
    assert_eq!(settler.settle(10.1), None);
    // A change in the first moments replaces the first line and keeps its time and source.
    settler.propose(at_corner(GuideCorner::TopLeft), 10.2);
    assert_eq!(settler.settle(10.4), None);
    let first = settler.settle(10.5).unwrap();
    assert_eq!((first.at, first.source), (10.0, Source::Recording));
    assert_eq!(first.guide.corner, GuideCorner::TopLeft);
    // A burst of clicks on the grid and the menus: one line, the last state, at the time of the last.
    settler.propose(at_corner(GuideCorner::TopRight), 20.0);
    settler.propose(at_corner(GuideCorner::BottomRight), 20.15);
    settler.propose(large, 20.25);
    assert_eq!(settler.due(), Some(20.55));
    assert_eq!(settler.settle(20.5), None);
    let burst = settler.settle(20.55).unwrap();
    assert_eq!((burst.at, burst.source), (20.25, Source::Overlay));
    assert_eq!(burst.guide, large);
    assert_eq!(settler.logged(), Some(&large));
    // There and back before it settles: nothing.
    settler.propose(at_corner(GuideCorner::TopLeft), 30.0);
    settler.propose(large, 30.1);
    assert_eq!(settler.pending(), None);
    assert_eq!(settler.settle(31.0), None);
    // Stopping drops what has not settled.
    let screen = CameraGuide {
        layout: GuideLayout::Screen,
        ..CameraGuide::default()
    };
    settler.propose(screen, 40.0);
    settler.end();
    assert_eq!(settler.settle(41.0), None);
    assert!(!settler.is_active());
}
