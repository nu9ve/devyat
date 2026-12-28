//! Rectangles: physical pixels for Windows, points for the manifest, and where a picture goes in its video.

use windows::Win32::Foundation::RECT;

/// Physical pixels. On the desktop, from the main display's top left; inside a source, from its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Points: physical pixels divided by the scale of their display.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl PixelRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn right(&self) -> i32 {
        self.x + self.width
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// The common part, or `None` when there is none.
    pub fn intersection(&self, other: &Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = self.right().min(other.right()) - x;
        let height = self.bottom().min(other.bottom()) - y;
        (width > 0 && height > 0).then_some(Self::new(x, y, width, height))
    }
}

impl From<RECT> for PixelRect {
    fn from(rect: RECT) -> Self {
        Self::new(
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        )
    }
}

impl From<PixelRect> for RECT {
    fn from(rect: PixelRect) -> Self {
        Self {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        }
    }
}

/// The part of a captured picture that is drawn, and where it lands in the video. The rest is black.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placement {
    pub source: PixelRect,
    pub target: PixelRect,
}

/// Places a picture of `content` pixels in a video whose size was fixed when the recording started. While the
/// source keeps its shape it fills the video; a window that changed gets bands.
pub(crate) fn place(content: (i32, i32), crop: Option<PixelRect>, output: (i32, i32)) -> Placement {
    let whole = PixelRect::new(0, 0, content.0, content.1);
    let source = crop
        .and_then(|crop| crop.intersection(&whole))
        .unwrap_or(whole);
    Placement {
        source,
        target: fit((source.width, source.height), output),
    }
}

fn fit(source: (i32, i32), output: (i32, i32)) -> PixelRect {
    let (width, height) = (f64::from(source.0.max(1)), f64::from(source.1.max(1)));
    let scale = (f64::from(output.0) / width).min(f64::from(output.1) / height);
    // Even sides and corners: 4:2:0 color covers two pixels each way.
    let even = |side: f64, limit: i32| (((side / 2.0).round() as i32) * 2).clamp(2, limit.max(2));
    // Rounding a size to even must not leave a line of black at the edge.
    let snap = |side: i32, limit: i32| if limit - side <= 2 { limit } else { side };
    let width = snap(even(width * scale, output.0), output.0);
    let height = snap(even(height * scale, output.1), output.1);
    PixelRect::new(
        (output.0 - width) / 4 * 2,
        (output.1 - height) / 4 * 2,
        width,
        height,
    )
}

/// A display before its place in points is known.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    pub pixels: PixelRect,
    pub scale: f64,
    pub is_primary: bool,
}

/// Places the displays in one plane of points. Windows has none: with different scales, dividing each display's
/// pixels by its own scale would make neighbors overlap. The main display goes at its own origin and each of the
/// others next to one already placed that it touches.
pub(crate) fn arrange(screens: &[Screen]) -> Vec<PointRect> {
    let mut placed: Vec<Option<PointRect>> = screens
        .iter()
        .map(|screen| screen.is_primary.then(|| divided(screen, screen.scale)))
        .collect();
    loop {
        let next = screens.iter().enumerate().find_map(|(index, screen)| {
            if placed[index].is_some() {
                return None;
            }
            screens
                .iter()
                .zip(&placed)
                .find_map(|(anchor, points)| beside(screen, anchor, points.as_ref()?))
                .map(|points| (index, points))
        });
        let Some((index, points)) = next else { break };
        placed[index] = Some(points);
    }
    // One that touches no other, which Windows does not allow, keeps its distance to the main one.
    let main = screens
        .iter()
        .find(|screen| screen.is_primary)
        .map_or(1.0, |screen| screen.scale);
    screens
        .iter()
        .zip(placed)
        .map(|(screen, points)| points.unwrap_or_else(|| divided(screen, main)))
        .collect()
}

/// The display with its own size in points and its corner divided by `origin_scale`.
fn divided(screen: &Screen, origin_scale: f64) -> PointRect {
    PointRect {
        x: f64::from(screen.pixels.x) / origin_scale,
        y: f64::from(screen.pixels.y) / origin_scale,
        width: f64::from(screen.pixels.width) / screen.scale,
        height: f64::from(screen.pixels.height) / screen.scale,
    }
}

fn beside(screen: &Screen, anchor: &Screen, points: &PointRect) -> Option<PointRect> {
    let (own, other) = (screen.pixels, anchor.pixels);
    let size = divided(screen, 1.0);
    // Along the shared edge, distances are measured on the anchor.
    let x = points.x + f64::from(own.x - other.x) / anchor.scale;
    let y = points.y + f64::from(own.y - other.y) / anchor.scale;
    let shares_rows = own.y < other.bottom() && other.y < own.bottom();
    let shares_columns = own.x < other.right() && other.x < own.right();
    let (x, y) = if own.x == other.right() && shares_rows {
        (points.x + points.width, y)
    } else if own.right() == other.x && shares_rows {
        (points.x - size.width, y)
    } else if own.y == other.bottom() && shares_columns {
        (x, points.y + points.height)
    } else if own.bottom() == other.y && shares_columns {
        (x, points.y - size.height)
    } else {
        return None;
    };
    Some(PointRect { x, y, ..size })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: (i32, i32) = (1920, 1080);

    #[test]
    fn a_picture_of_the_same_shape_fills_the_video() {
        let whole = PixelRect::new(0, 0, 1920, 1080);
        assert_eq!(place(FULL, None, FULL).target, whole);
        assert_eq!(place((3840, 2160), None, FULL).target, whole);
        // 801 × 601 is recorded at 800 × 600: no black line at the edge.
        assert_eq!(
            place((801, 601), None, (800, 600)).target,
            PixelRect::new(0, 0, 800, 600)
        );
        assert_eq!(
            place((1366, 769), None, (1366, 768)).target,
            PixelRect::new(0, 0, 1366, 768)
        );
    }

    #[test]
    fn a_window_that_changed_shape_gets_bands() {
        let tall = place((500, 1000), None, FULL).target;
        assert_eq!(tall, PixelRect::new(690, 0, 540, 1080));
        let wide = place((2000, 500), None, FULL).target;
        assert_eq!(wide, PixelRect::new(0, 300, 1920, 480));
        let odd = place((333, 1000), None, FULL).target;
        assert!([odd.x, odd.y, odd.width, odd.height].map(|side| side % 2) == [0; 4]);
    }

    #[test]
    fn a_region_is_cut_and_stays_inside_the_picture() {
        let crop = PixelRect::new(100, 50, 640, 360);
        let inside = place(FULL, Some(crop), (640, 360));
        assert_eq!(inside.source, crop);
        assert_eq!(inside.target, PixelRect::new(0, 0, 640, 360));
        // The display changed to a smaller resolution during the recording.
        let smaller = place((400, 300), Some(crop), (640, 360));
        assert_eq!(smaller.source, PixelRect::new(100, 50, 300, 250));
        let outside = place((90, 40), Some(crop), (640, 360));
        assert_eq!(outside.source, PixelRect::new(0, 0, 90, 40));
    }

    fn screen(x: i32, y: i32, width: i32, height: i32, scale: f64) -> Screen {
        Screen {
            pixels: PixelRect::new(x, y, width, height),
            scale,
            is_primary: x == 0 && y == 0,
        }
    }

    fn corners(screens: &[Screen]) -> Vec<(f64, f64, f64, f64)> {
        arrange(screens)
            .iter()
            .map(|rect| (rect.x, rect.y, rect.width, rect.height))
            .collect()
    }

    #[test]
    fn one_display_is_its_pixels_over_its_scale() {
        assert_eq!(
            corners(&[screen(0, 0, 2880, 1800, 1.5)]),
            [(0.0, 0.0, 1920.0, 1200.0)]
        );
    }

    #[test]
    fn displays_of_different_scales_touch_without_overlapping() {
        // Main at 150 %, then two at 100 % in a row to its right, listed backwards.
        let row = [
            screen(4800, 0, 1920, 1080, 1.0),
            screen(2880, 0, 1920, 1080, 1.0),
            screen(0, 0, 2880, 1620, 1.5),
        ];
        assert_eq!(
            corners(&row),
            [
                (3840.0, 0.0, 1920.0, 1080.0),
                (1920.0, 0.0, 1920.0, 1080.0),
                (0.0, 0.0, 1920.0, 1080.0)
            ]
        );
        // One at 200 % to the left and another below.
        let around = [
            screen(0, 0, 1920, 1080, 1.0),
            screen(-3840, 0, 3840, 2160, 2.0),
            screen(0, 1080, 1600, 900, 1.25),
        ];
        assert_eq!(
            corners(&around),
            [
                (0.0, 0.0, 1920.0, 1080.0),
                (-1920.0, 0.0, 1920.0, 1080.0),
                (0.0, 1080.0, 1280.0, 720.0)
            ]
        );
    }
}
