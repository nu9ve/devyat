use crate::{
    Fit, Mask, Rect, SceneCorner, ScenePreset, SceneRect, SceneSourceRef, SceneState, Size,
};
use std::collections::HashMap;

/// Where a layer lands, in pixels of the scene, and which part of its source it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub layer_index: usize,
    pub source: SceneSourceRef,
    pub destination: Rect,
    /// Part of the source to show, in 0…1 of it: `fill` crops it, `fit` shows all of it.
    pub crop: Rect,
    /// The destination shrunk to the source's shape with `fit`; the same as `destination` with `fill`.
    pub content: Rect,
    pub radius: f64,
    pub mirror: bool,
    pub opacity: f64,
    pub feather: f64,
    pub shadow: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneLayout {
    pub size: Size,
    /// Back to front.
    pub placements: Vec<Placement>,
}

impl SceneLayout {
    /// Margin of a moved PiP from the scene's edges, as a fraction of the shorter side.
    pub const PIP_MARGIN: f64 = 0.03;

    /// `source_sizes` gives the size of each source's picture. A source without one is drawn as if it had the
    /// layer's shape, without a crop.
    pub fn new(
        scene: &ScenePreset,
        state: &SceneState,
        source_sizes: &HashMap<SceneSourceRef, Size>,
    ) -> Self {
        let size = scene.canvas();
        let mut placements = Vec::with_capacity(scene.layers.len());
        for (layer_index, layer) in scene.layers.iter().enumerate() {
            let mut rect = layer.rect;
            if layer.is_pip() {
                if !state.pip_visible {
                    continue;
                }
                if let Some(corner) = state.pip_corner {
                    rect = Self::move_to(rect, corner, size.aspect());
                }
            }
            let mut destination = Rect::new(
                rect.x * size.width,
                rect.y * size.height,
                rect.width * size.width,
                rect.height * size.height,
            );
            let mut radius = layer.radius;
            if layer.mask == Mask::Circle {
                // Square on the corner the layer sits in, so a PiP keeps its margin.
                destination = Self::square(destination, Self::corner_of(rect));
                radius = 0.5;
            }
            let source_size = source_sizes.get(&layer.source).copied();
            let (crop, content) = frame(destination, layer.fit, source_size);
            placements.push(Placement {
                layer_index,
                source: layer.source.clone(),
                destination,
                crop,
                content,
                radius,
                mirror: layer.mirror,
                opacity: layer.opacity,
                feather: layer.feather,
                shadow: layer.shadow,
            });
        }
        Self { size, placements }
    }

    /// The largest square inside `rect`, against the side of `corner`.
    pub fn square(rect: Rect, corner: SceneCorner) -> Rect {
        let side = rect.width.min(rect.height);
        let x = if corner.is_left() {
            rect.x
        } else {
            rect.max_x() - side
        };
        let y = if corner.is_top() {
            rect.y
        } else {
            rect.max_y() - side
        };
        Rect::new(x, y, side, side)
    }

    /// The corner a rectangle is closest to.
    pub fn corner_of(rect: SceneRect) -> SceneCorner {
        let is_left = rect.x + rect.width / 2.0 < 0.5;
        let is_top = rect.y + rect.height / 2.0 < 0.5;
        match (is_top, is_left) {
            (true, true) => SceneCorner::TopLeft,
            (true, false) => SceneCorner::TopRight,
            (false, false) => SceneCorner::BottomRight,
            (false, true) => SceneCorner::BottomLeft,
        }
    }

    /// The same rectangle in another corner, with the same margin in pixels on both axes. `aspect` is the
    /// scene's width over its height.
    pub fn move_to(rect: SceneRect, corner: SceneCorner, aspect: f64) -> SceneRect {
        let (margin_x, margin_y) = if aspect >= 1.0 {
            (Self::PIP_MARGIN / aspect, Self::PIP_MARGIN)
        } else {
            (Self::PIP_MARGIN, Self::PIP_MARGIN * aspect)
        };
        let x = if corner.is_left() {
            margin_x
        } else {
            1.0 - margin_x - rect.width
        };
        let y = if corner.is_top() {
            margin_y
        } else {
            1.0 - margin_y - rect.height
        };
        SceneRect::new(x.max(0.0), y.max(0.0), rect.width, rect.height)
    }
}

/// The part of the source to show, and where it goes inside `destination`.
fn frame(destination: Rect, fit: Fit, source: Option<Size>) -> (Rect, Rect) {
    let whole = Rect::new(0.0, 0.0, 1.0, 1.0);
    let Some(source) = source.filter(|source| !source.is_empty() && !destination.size().is_empty())
    else {
        return (whole, destination);
    };
    let (wanted, given) = (destination.size().aspect(), source.aspect());
    match fit {
        Fit::Fill if given > wanted => {
            let width = wanted / given;
            let crop = Rect::new((1.0 - width) / 2.0, 0.0, width, 1.0);
            (crop, destination)
        }
        Fit::Fill if given < wanted => {
            let height = given / wanted;
            let crop = Rect::new(0.0, (1.0 - height) / 2.0, 1.0, height);
            (crop, destination)
        }
        Fit::Fit if given > wanted => {
            let height = destination.width / given;
            let y = destination.mid_y() - height / 2.0;
            let content = Rect::new(destination.x, y, destination.width, height);
            (whole, content)
        }
        Fit::Fit if given < wanted => {
            let width = destination.height * given;
            let x = destination.mid_x() - width / 2.0;
            let content = Rect::new(x, destination.y, width, destination.height);
            (whole, content)
        }
        _ => (whole, destination),
    }
}
