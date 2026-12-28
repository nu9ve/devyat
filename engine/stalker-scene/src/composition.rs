//! Clipper's geometry: where screen and camera go in the render for each layout.

use crate::{CameraGuide, GuideCanvas, GuideLayout, Rect, Size};

/// The render's frame, and the screen and the camera in it, in pixels of the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Composition {
    pub canvas: Size,
    pub screen: Option<Rect>,
    pub camera: Option<Rect>,
    /// The camera is drawn over the screen (with `doors` on the left it is the one behind).
    pub camera_on_top: bool,
}

/// `geometry::even`: truncated to an even number, at least 2.
fn even(value: f64) -> i64 {
    (value.trunc() as i64 / 2 * 2).max(2)
}

impl CameraGuide {
    /// The camera's shape where Clipper reads it from the file.
    pub const CAMERA_ASPECT: f64 = 16.0 / 9.0;

    /// The edit's frame in pixels, for a screen recorded at `screen` pixels.
    pub fn canvas_size(&self, screen: Size) -> (i64, i64) {
        match self.canvas {
            GuideCanvas::Source => (even(screen.width), even(screen.height)),
            GuideCanvas::Hd1080p => (1920, 1080),
            GuideCanvas::Hd43 => (1440, 1080),
        }
    }

    /// The camera in a corner, in pixels of the canvas: `hd_pip_size` and `legacy_pip_origin` (not a preview).
    pub fn pip_rect(&self, width: i64, height: i64) -> Rect {
        let base = self.aspect.height(self.size) * height as f64 / 1080.0;
        let (pip_width, pip_height) = (even(base * self.aspect.ratio()), even(base));
        let share = |side: i64, part: f64| (side as f64 * part).round() as i64;
        // safe_area: 4 % of each side (landscape and source), at least 14 px.
        let (safe_x, safe_y) = (share(width, 0.04).max(14), share(height, 0.04).max(14));
        // clock_font_size: 14, plus 12 in hd_1080p; padding at least 16 px.
        let clock = if self.canvas == GuideCanvas::Hd1080p {
            26
        } else {
            14
        };
        let cushion = safe_y + clock + share(height, 0.03).max(16);
        let x = if self.corner.is_left() {
            safe_x
        } else {
            width - pip_width - safe_x
        };
        let y = if self.corner.is_top() {
            cushion
        } else {
            height - pip_height - cushion
        };
        Rect::new(
            x.clamp(0, (width - pip_width).max(0)) as f64,
            y.clamp(0, (height - pip_height).max(0)) as f64,
            pip_width as f64,
            pip_height as f64,
        )
    }

    /// Screen and camera in the render, after `cinematic_layouts.poses`, `split_focus_pose` and the legacy PiP
    /// of Clipper. Approximate where Clipper reads the camera itself: its shape (`camera_aspect`), the face it
    /// follows in `split_focus`, and the turn of `doors`, which is flat here.
    pub fn composition(&self, screen: Size, camera_aspect: f64) -> Composition {
        let (width, height) = self.canvas_size(screen);
        let (w, h) = (width as f64, height as f64);
        let full = Rect::new(0.0, 0.0, w, h);
        let right = self.camera_on_right();
        // The poses are for a camera on the left.
        let sided = |rect: Rect| {
            let x = if right { w - rect.max_x() } else { rect.x };
            Rect { x, ..rect }
        };
        let part = |x: f64, y: f64, width: f64, height: f64| {
            Rect::new(w * x, h * y, w * width, h * height)
        };
        let mut camera_on_top = true;
        let (shown, camera) = match self.layout {
            GuideLayout::Pip => (
                Some(full.contain(screen)),
                Some(self.pip_rect(width, height)),
            ),
            GuideLayout::PipCenter => (Some(full.contain(screen)), Some(centered_camera(w, h))),
            GuideLayout::SplitFocus | GuideLayout::SplitEqual => {
                let ratio = if self.layout == GuideLayout::SplitEqual {
                    0.5
                } else {
                    1.0 / 3.0
                };
                let camera_width = (w * ratio / 2.0).round() * 2.0;
                let panel = w - camera_width;
                let inset = (32.0 * h / 1080.0).round().max(0.0);
                let (slot_x, camera_x) = if right {
                    (0.0, panel)
                } else {
                    (camera_width, 0.0)
                };
                let slot = Rect::new(slot_x, 0.0, panel, h).inset(inset);
                (
                    Some(slot.contain(screen)),
                    Some(Rect::new(camera_x, 0.0, camera_width, h)),
                )
            }
            GuideLayout::CineRail => (
                Some(sided(part(0.275, 0.07, 0.69, 0.86).contain(screen))),
                Some(sided(part(0.035, 0.065, 0.21, 0.87))),
            ),
            GuideLayout::Diptych => (
                Some(sided(part(0.42, 0.07, 0.545, 0.86).contain(screen))),
                Some(sided(part(0.035, 0.115, 0.35, 0.77))),
            ),
            GuideLayout::Doors => {
                // The first card on the left, the second on the right and over it.
                let first = part(0.01, 0.06, 0.84, 0.88);
                let second = part(0.15, 0.06, 0.84, 0.88);
                let (screen_card, camera_card) = if right {
                    (first, second)
                } else {
                    (second, first)
                };
                camera_on_top = right;
                (
                    Some(screen_card.contain(screen)),
                    Some(camera_card.contain(Size::new(camera_aspect, 1.0))),
                )
            }
            GuideLayout::Screen => (Some(full.contain(screen)), None),
            GuideLayout::Camera => (None, Some(full)),
        };
        Composition {
            canvas: Size::new(w, h),
            screen: shown,
            camera,
            camera_on_top,
        }
    }

    /// The camera over the recorded screen, in 0…1 of the screen; `None` when the stretch shows only one of
    /// them. It may pass the screen's edges (over the bands, or beside a smaller screen).
    pub fn camera_over_screen(&self, screen: Size) -> Option<Rect> {
        let composition = self.composition(screen, Self::CAMERA_ASPECT);
        let area = composition.screen.filter(|area| !area.size().is_empty())?;
        let camera = composition.camera?;
        Some(Rect::new(
            (camera.x - area.x) / area.width,
            (camera.y - area.y) / area.height,
            camera.width / area.width,
            camera.height / area.height,
        ))
    }

    /// The PiP over the recorded screen, in 0…1 of the screen, whatever the layout: the guide's frame.
    pub fn frame(&self, screen: Size) -> Rect {
        let pip = Self {
            layout: GuideLayout::Pip,
            ..*self
        };
        pip.camera_over_screen(screen).unwrap_or_default()
    }

    /// The corner radius as a fraction of the screen's height (`pip_radius` scaled by the canvas).
    pub fn radius_fraction(&self, screen: Size) -> f64 {
        if screen.is_empty() {
            return 0.0;
        }
        let (width, height) = self.canvas_size(screen);
        let area = Rect::new(0.0, 0.0, width as f64, height as f64).contain(screen);
        self.radius as f64 * width.min(height) as f64 / 1080.0 / area.height
    }
}

/// Half of the frame's area at 16:9, within 94 % of each side.
fn centered_camera(w: f64, h: f64) -> Rect {
    let mut width = (w * 0.94).min((w * h * 0.5 * 16.0 / 9.0).sqrt());
    let mut height = width * 9.0 / 16.0;
    if height > h * 0.94 {
        height = h * 0.94;
        width = height * 16.0 / 9.0;
    }
    Rect::new((w - width) / 2.0, (h - height) / 2.0, width, height)
}
