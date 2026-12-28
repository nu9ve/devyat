use crate::names::named;
use crate::{Rect, SceneEvent, Size, Source};
use serde::{Deserialize, Serialize};
use serde_json::Value;

named! {
    /// `multicam_legacy_pip_position`.
    pub enum GuideCorner {
        TopLeft = "top_left",
        TopRight = "top_right",
        BottomLeft = "bottom_left",
        BottomRight = "bottom_right",
    }
}

impl GuideCorner {
    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::TopLeft => "arriba a la izquierda",
            Self::TopRight => "arriba a la derecha",
            Self::BottomLeft => "abajo a la izquierda",
            Self::BottomRight => "abajo a la derecha",
        }
    }

    /// The corner nearest to a point in 0…1 of the screen: where a dragged guide lands.
    pub fn nearest(x: f64, y: f64) -> Self {
        match (y < 0.5, x < 0.5) {
            (true, true) => Self::TopLeft,
            (true, false) => Self::TopRight,
            (false, true) => Self::BottomLeft,
            (false, false) => Self::BottomRight,
        }
    }
}

named! {
    /// `multicam_pip_aspect`, without `source`, which depends on the camera.
    pub enum GuideAspect {
        Portrait = "3:4",
        Square = "1:1",
        Classic = "4:3",
        Wide = "16:9",
    }
}

impl GuideAspect {
    pub(crate) fn ratio(self) -> f64 {
        match self {
            Self::Portrait => 3.0 / 4.0,
            Self::Square => 1.0,
            Self::Classic => 4.0 / 3.0,
            Self::Wide => 16.0 / 9.0,
        }
    }

    /// Clipper's base height at 1080.
    pub(crate) fn height(self, size: GuideSize) -> f64 {
        let [s, m, l, xl] = match self {
            Self::Portrait => [400.0, 460.0, 500.0, 540.0],
            Self::Square => [300.0, 360.0, 420.0, 460.0],
            Self::Classic => [300.0, 360.0, 432.0, 480.0],
            Self::Wide => [270.0, 300.0, 340.0, 380.0],
        };
        match size {
            GuideSize::S => s,
            GuideSize::M => m,
            GuideSize::L => l,
            GuideSize::Xl => xl,
        }
    }
}

named! {
    /// `multicam_pip_size`.
    pub enum GuideSize {
        S = "s",
        M = "m",
        L = "l",
        Xl = "xl",
    }
}

named! {
    /// The edit's frame: the screen's own size (`output_preset: auto`, `output_layout: source`) or a preset.
    pub enum GuideCanvas {
        Source = "source",
        Hd1080p = "hd_1080p",
        Hd43 = "hd_4_3",
    }
}

impl GuideCanvas {
    pub fn title(self) -> &'static str {
        match self {
            Self::Source => "Como la pantalla",
            Self::Hd1080p => "16:9 · 1920 × 1080",
            Self::Hd43 => "4:3 · 1440 × 1080",
        }
    }
}

named! {
    /// How Clipper puts screen and camera together: a `layout` of its `program_edit` (stalker-clipper 1.7).
    /// Only the ones it draws on a landscape frame; `pip_reverse` is left out (the screen would be the small one).
    pub enum GuideLayout {
        Pip = "pip",
        PipCenter = "pip_center",
        SplitFocus = "split_focus",
        SplitEqual = "split_equal",
        CineRail = "cine_rail",
        Diptych = "diptych",
        Doors = "doors",
        /// `fullscreen` with the screen as the primary: no camera in this stretch.
        Screen = "screen",
        /// `fullscreen` with the camera as the primary.
        Camera = "camera",
    }
}

impl GuideLayout {
    /// The `layout` of Clipper's `ProgramEditSegment`.
    pub fn program_layout(self) -> &'static str {
        match self {
            Self::Screen | Self::Camera => "fullscreen",
            _ => self.as_str(),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Pip => "Cámara en una esquina",
            Self::PipCenter => "Cámara al centro",
            Self::SplitFocus => "Cámara a un lado (un tercio)",
            Self::SplitEqual => "Mitad y mitad",
            Self::CineRail => "Riel de cine",
            Self::Diptych => "Díptico",
            Self::Doors => "Puertas",
            Self::Screen => "Sólo la pantalla",
            Self::Camera => "Sólo la cámara",
        }
    }

    pub fn short_title(self) -> &'static str {
        match self {
            Self::Pip => "Esquina",
            Self::PipCenter => "Centro",
            Self::SplitFocus => "Un tercio",
            Self::SplitEqual => "Mitades",
            Self::CineRail => "Riel",
            Self::Diptych => "Díptico",
            Self::Doors => "Puertas",
            Self::Screen => "Pantalla",
            Self::Camera => "Cámara",
        }
    }

    /// The camera goes on the left or the right: the side of `pip_position`, as Clipper reads it.
    pub fn has_side(self) -> bool {
        matches!(
            self,
            Self::SplitFocus | Self::SplitEqual | Self::CineRail | Self::Diptych | Self::Doors
        )
    }

    /// Aspect, size and corner only count for the PiP in a corner.
    pub fn is_pip(self) -> bool {
        self == Self::Pip
    }

    pub fn is_landscape_only(self) -> bool {
        !matches!(self, Self::Pip | Self::Screen | Self::Camera)
    }

    pub fn shows_camera(self) -> bool {
        self != Self::Screen
    }

    /// What Clipper can draw on a frame of this shape.
    pub fn available(width: i64, height: i64) -> Vec<Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|layout| width > height || !layout.is_landscape_only())
            .collect()
    }
}

/// Where Clipper's multicam will put the camera over a screen recording, so it can be seen while recording and
/// written to `scene.ndjson` as `pip_layout` lines (stalker-clipper 1.7). Its geometry is a copy of Clipper's
/// (`multicam_manifest/geometry.rs`), so what the guide shows is what the edit gets. Clipper places the camera
/// again from the names, not from the rectangle.
///
/// Its JSON is `settings.camera_guide`. An absent or unknown value takes Clipper's default, and a guide kept
/// before 1.7 has no layout: it is a PiP.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredGuide")]
pub struct CameraGuide {
    pub layout: GuideLayout,
    pub corner: GuideCorner,
    pub aspect: GuideAspect,
    pub size: GuideSize,
    pub canvas: GuideCanvas,
    /// `multicam_pip_radius`, in px at 1080.
    pub radius: i64,
}

/// Clipper's defaults for a new group.
impl Default for CameraGuide {
    fn default() -> Self {
        Self {
            layout: GuideLayout::Pip,
            corner: GuideCorner::TopRight,
            aspect: GuideAspect::Portrait,
            size: GuideSize::M,
            canvas: GuideCanvas::Source,
            radius: 16,
        }
    }
}

#[derive(Deserialize)]
struct StoredGuide {
    layout: Option<Value>,
    corner: Option<Value>,
    aspect: Option<Value>,
    size: Option<Value>,
    canvas: Option<Value>,
    radius: Option<Value>,
}

impl From<StoredGuide> for CameraGuide {
    fn from(stored: StoredGuide) -> Self {
        fn known<T: serde::de::DeserializeOwned>(value: Option<Value>, default: T) -> T {
            value
                .and_then(|value| serde_json::from_value(value).ok())
                .unwrap_or(default)
        }
        let base = Self::default();
        Self {
            layout: known(stored.layout, base.layout),
            corner: known(stored.corner, base.corner),
            aspect: known(stored.aspect, base.aspect),
            size: known(stored.size, base.size),
            canvas: known(stored.canvas, base.canvas),
            radius: known(stored.radius, base.radius),
        }
    }
}

impl CameraGuide {
    /// The camera's side, for the layouts that have one.
    pub fn camera_on_right(&self) -> bool {
        !self.corner.is_left()
    }

    /// The `pip_layout` line of `scene.ndjson`, for a screen recorded at `screen` pixels.
    pub fn event(&self, t: i64, screen: Size, source: Source) -> SceneEvent {
        let mut event = SceneEvent::new(t.max(0), "pip_layout", source)
            .with("track", "screen")
            .with("layout", self.layout.program_layout())
            .with("pip_position", self.corner.as_str())
            .with("pip_aspect", self.aspect.as_str())
            .with("pip_size", self.size.as_str())
            .with("pip_radius", self.radius)
            .with("canvas", self.canvas.as_str())
            .with("visible", self.layout.shows_camera());
        if matches!(self.layout, GuideLayout::Screen | GuideLayout::Camera) {
            event = event.with("primary", self.layout.as_str());
        }
        if let Some(rect) = self.camera_over_screen(screen) {
            event = event.with("rect", rect);
        }
        event
    }
}

/// `[x, y, width, height]` with four decimals.
impl From<Rect> for crate::FieldValue {
    fn from(rect: Rect) -> Self {
        let sides = [rect.x, rect.y, rect.width, rect.height];
        Self::Numbers(
            sides
                .map(|side| (side * 10_000.0).round() / 10_000.0)
                .to_vec(),
        )
    }
}
