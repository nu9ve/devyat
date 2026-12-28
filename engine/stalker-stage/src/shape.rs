//! The shapes of the scene window: it keeps the one of its scene however it is dragged.

use stalker_capture::geometry::PixelRect;

/// How wide the window opens the first time, at 100 %, and the least it can be.
const FIRST_WIDTH: f64 = 960.0;
const LEAST_WIDTH: f64 = 240.0;

/// Where the person left the window: its corner in the desktop, and the size of its picture. In pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// What the window adds around its picture, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Border {
    pub width: i32,
    pub height: i32,
}

/// The side or corner that is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Edge {
    pub is_left: bool,
    pub is_top: bool,
    /// Only the top or the bottom: the height rules, and the width follows it.
    pub is_vertical: bool,
}

pub(crate) fn least_width(dpi: u32) -> i32 {
    (LEAST_WIDTH * scale(dpi)).round() as i32
}

fn scale(dpi: u32) -> f64 {
    f64::from(dpi) / 96.0
}

pub(crate) fn height_for(width: i32, aspect: f64) -> i32 {
    ((f64::from(width) / aspect).round() as i32).max(1)
}

/// The window that is dragged to `wanted`, with the shape of the scene inside. The opposite side stays.
pub(crate) fn keep_aspect(
    wanted: PixelRect,
    edge: Edge,
    border: Border,
    aspect: f64,
    least: i32,
) -> PixelRect {
    let inside = if edge.is_vertical {
        let height = f64::from((wanted.height - border.height).max(1));
        (height * aspect).round() as i32
    } else {
        wanted.width - border.width
    }
    .max(least);
    let width = inside + border.width;
    let height = height_for(inside, aspect) + border.height;
    let x = if edge.is_left {
        wanted.right() - width
    } else {
        wanted.x
    };
    let y = if edge.is_top {
        wanted.bottom() - height
    } else {
        wanted.y
    };
    PixelRect::new(x, y, width, height)
}

/// Where it opens without a place: in the middle of the free part of the screen, never larger than it.
pub(crate) fn first_place(free: PixelRect, dpi: u32, border: Border, aspect: f64) -> PixelRect {
    let wanted = (FIRST_WIDTH * scale(dpi)).round() as i32;
    let size = inside(free, wanted, border, aspect);
    PixelRect::new(
        free.x + (free.width - size.0) / 2,
        free.y + (free.height - size.1) / 2,
        size.0,
        size.1,
    )
}

/// The size of the window for a picture `wanted` pixels wide, reduced until it fits in `free`.
pub(crate) fn inside(free: PixelRect, wanted: i32, border: Border, aspect: f64) -> (i32, i32) {
    let tallest = f64::from((free.height - border.height).max(1)) * aspect;
    let width = wanted
        .min(free.width - border.width)
        .min(tallest.floor() as i32)
        .max(1);
    (
        width + border.width,
        height_for(width, aspect) + border.height,
    )
}

/// The largest part of `width` × `height` with the shape of the scene, centered. When the window is maximized or
/// snapped, the rest stays black.
pub(crate) fn fitted(width: u32, height: u32, aspect: f64) -> [f32; 4] {
    let (width, height) = (f64::from(width), f64::from(height));
    // A pixel of rounding is not a bar.
    if (width / aspect - height).abs() <= 1.0 {
        return [0.0, 0.0, width as f32, height as f32];
    }
    let (inner_width, inner_height) = if width / height > aspect {
        ((height * aspect).round(), height)
    } else {
        (width, (width / aspect).round())
    };
    [
        ((width - inner_width) / 2.0).floor() as f32,
        ((height - inner_height) / 2.0).floor() as f32,
        inner_width as f32,
        inner_height as f32,
    ]
}

/// What is left of `whole` without `hole`, in pieces that do not overlap.
pub(crate) fn without(whole: &[PixelRect], hole: PixelRect) -> Vec<PixelRect> {
    let mut left = Vec::with_capacity(whole.len());
    for piece in whole {
        let Some(cut) = piece.intersection(&hole) else {
            left.push(*piece);
            continue;
        };
        let pieces = [
            PixelRect::new(piece.x, piece.y, piece.width, cut.y - piece.y),
            PixelRect::new(
                piece.x,
                cut.bottom(),
                piece.width,
                piece.bottom() - cut.bottom(),
            ),
            PixelRect::new(piece.x, cut.y, cut.x - piece.x, cut.height),
            PixelRect::new(cut.right(), cut.y, piece.right() - cut.right(), cut.height),
        ];
        left.extend(
            pieces
                .into_iter()
                .filter(|piece| piece.width > 0 && piece.height > 0),
        );
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f64 = 16.0 / 9.0;
    const BORDER: Border = Border {
        width: 16,
        height: 39,
    };

    #[test]
    fn a_dragged_window_keeps_the_shape_of_its_scene() {
        let right = Edge {
            is_left: false,
            is_top: false,
            is_vertical: false,
        };
        let wanted = PixelRect::new(100, 50, 976, 1_000);
        let kept = keep_aspect(wanted, right, BORDER, WIDE, 240);
        assert_eq!(kept, PixelRect::new(100, 50, 976, 579));

        let bottom = Edge {
            is_vertical: true,
            ..right
        };
        let wanted = PixelRect::new(100, 50, 400, 579);
        let kept = keep_aspect(wanted, bottom, BORDER, WIDE, 240);
        assert_eq!(kept, PixelRect::new(100, 50, 976, 579));
    }

    #[test]
    fn the_side_that_is_not_dragged_stays() {
        let top_left = Edge {
            is_left: true,
            is_top: true,
            is_vertical: false,
        };
        let wanted = PixelRect::new(100, 50, 976, 700);
        let kept = keep_aspect(wanted, top_left, BORDER, WIDE, 240);
        assert_eq!((kept.right(), kept.bottom()), (1_076, 750));
        assert_eq!((kept.width, kept.height), (976, 579));
    }

    #[test]
    fn a_window_is_never_too_small() {
        let left = Edge {
            is_left: true,
            is_top: false,
            is_vertical: false,
        };
        let kept = keep_aspect(PixelRect::new(500, 0, 20, 20), left, BORDER, WIDE, 240);
        assert_eq!(kept, PixelRect::new(264, 0, 256, 174));
        assert_eq!(least_width(144), 360);
    }

    #[test]
    fn it_opens_in_the_middle_and_inside_the_screen() {
        let free = PixelRect::new(0, 0, 1_920, 1_040);
        let first = first_place(free, 96, BORDER, WIDE);
        assert_eq!(first, PixelRect::new(472, 230, 976, 579));
        // A tall scene does not fit at that width.
        let tall = first_place(free, 96, BORDER, 9.0 / 16.0);
        assert!(tall.height <= 1_040 && tall.y >= 0, "{tall:?}");
        assert!((f64::from(tall.width - 16) / f64::from(tall.height - 39) - 0.5625).abs() < 0.01);
    }

    #[test]
    fn a_maximized_window_has_bars() {
        assert_eq!(fitted(960, 540, WIDE), [0.0, 0.0, 960.0, 540.0]);
        assert_eq!(fitted(961, 540, WIDE), [0.0, 0.0, 961.0, 540.0]);
        assert_eq!(fitted(1_920, 1_200, WIDE), [0.0, 60.0, 1_920.0, 1_080.0]);
        assert_eq!(fitted(1_920, 900, WIDE), [160.0, 0.0, 1_600.0, 900.0]);
    }

    #[test]
    fn what_a_window_covers_is_cut_out() {
        let whole = [PixelRect::new(0, 0, 100, 100)];
        assert_eq!(
            without(&whole, PixelRect::new(25, 25, 50, 50)),
            [
                PixelRect::new(0, 0, 100, 25),
                PixelRect::new(0, 75, 100, 25),
                PixelRect::new(0, 25, 25, 50),
                PixelRect::new(75, 25, 25, 50),
            ]
        );
        assert_eq!(without(&whole, PixelRect::new(-5, -5, 200, 200)), []);
        assert_eq!(without(&whole, PixelRect::new(200, 0, 10, 10)), whole);
        assert_eq!(
            without(&whole, PixelRect::new(50, -10, 100, 200)),
            [PixelRect::new(0, 0, 50, 100)]
        );
    }
}
