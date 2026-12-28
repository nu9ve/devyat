//! From the physical pixels of the hooks to the plane of points of the log, the same one as the manifest's
//! `geometry`.

use crate::geometry::PixelRect;
use crate::sources::Display;

/// The displays as they were when the recording started.
#[derive(Clone, Debug, Default)]
pub(super) struct Plane {
    displays: Vec<Display>,
}

impl Plane {
    pub fn new(displays: Vec<Display>) -> Self {
        Self { displays }
    }

    /// The hook reports where the mouse would have gone, which at an edge is outside of every display: that
    /// point goes back to the nearest one.
    pub fn point(&self, x: i32, y: i32) -> [f64; 2] {
        let nearest = self
            .displays
            .iter()
            .min_by_key(|display| distance(&display.pixels, x, y));
        let Some(display) = nearest else {
            return [f64::from(x), f64::from(y)];
        };
        let pixels = &display.pixels;
        let x = x.clamp(pixels.x, (pixels.right() - 1).max(pixels.x));
        let y = y.clamp(pixels.y, (pixels.bottom() - 1).max(pixels.y));
        convert(display, x, y)
    }

    /// `[x, y, width, height]` of a window or an icon, in the scale of the display that has most of it.
    pub fn rect(&self, bounds: PixelRect) -> [f64; 4] {
        let area = |display: &Display| {
            display.pixels.intersection(&bounds).map_or(0, |common| {
                i64::from(common.width) * i64::from(common.height)
            })
        };
        let center = (bounds.x + bounds.width / 2, bounds.y + bounds.height / 2);
        let display = self.displays.iter().max_by_key(|display| {
            let near = distance(&display.pixels, center.0, center.1);
            (area(display), std::cmp::Reverse(near))
        });
        let (width, height) = (f64::from(bounds.width), f64::from(bounds.height));
        let Some(display) = display else {
            return [f64::from(bounds.x), f64::from(bounds.y), width, height];
        };
        let [x, y] = convert(display, bounds.x, bounds.y);
        [x, y, width / display.scale, height / display.scale]
    }
}

fn convert(display: &Display, x: i32, y: i32) -> [f64; 2] {
    [
        display.points.x + f64::from(x - display.pixels.x) / display.scale,
        display.points.y + f64::from(y - display.pixels.y) / display.scale,
    ]
}

/// Squared pixels from a point to a rectangle; 0 inside.
fn distance(rect: &PixelRect, x: i32, y: i32) -> i64 {
    let away =
        |value: i32, start: i32, end: i32| i64::from((start - value).max(value - (end - 1)).max(0));
    let across = away(x, rect.x, rect.right());
    let down = away(y, rect.y, rect.bottom());
    across * across + down * down
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::PointRect;

    fn display(pixels: PixelRect, x: f64, scale: f64) -> Display {
        Display {
            handle: 1,
            id: "uno".to_owned(),
            name: "Uno".to_owned(),
            pixels,
            points: PointRect {
                x,
                y: 0.0,
                width: f64::from(pixels.width) / scale,
                height: f64::from(pixels.height) / scale,
            },
            scale,
            is_primary: x == 0.0,
        }
    }

    /// A 4K at 150 % and a Full HD at 100 % to its right.
    fn plane() -> Plane {
        Plane::new(vec![
            display(PixelRect::new(0, 0, 3840, 2160), 0.0, 1.5),
            display(PixelRect::new(3840, 0, 1920, 1080), 2560.0, 1.0),
        ])
    }

    #[test]
    fn each_display_divides_by_its_own_scale() {
        assert_eq!(plane().point(300, 150), [200.0, 100.0]);
        assert_eq!(plane().point(3840, 10), [2560.0, 10.0]);
        assert_eq!(plane().point(3940, 10), [2660.0, 10.0]);
    }

    #[test]
    fn a_point_past_the_edge_goes_back_to_the_nearest_display() {
        assert_eq!(plane().point(-5, -1), [0.0, 0.0]);
        assert_eq!(plane().point(5760, 1200), [4479.0, 1079.0]);
        assert_eq!(Plane::default().point(7, 8), [7.0, 8.0]);
    }

    #[test]
    fn a_window_takes_the_scale_of_the_display_with_most_of_it() {
        let inside = PixelRect::new(150, 75, 1200, 900);
        assert_eq!(plane().rect(inside), [100.0, 50.0, 800.0, 600.0]);
        let across = PixelRect::new(3740, 100, 1000, 500);
        assert_eq!(plane().rect(across), [2460.0, 100.0, 1000.0, 500.0]);
        // Outside of every display, the nearest one.
        let away = PixelRect::new(6000, 0, 100, 100);
        assert_eq!(plane().rect(away), [4720.0, 0.0, 100.0, 100.0]);
    }
}
