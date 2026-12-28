//! How the PiP and the camera look, as the page of the camera shows and changes them, after `CameraSettings.swift`.
//! An edit goes to every scene at once: the PiP to those that have one, and the mirror to every camera.

use crate::error::{Answer, Failure};
use crate::params::Params;
use serde_json::{Value, json};
use stalker_scene::{Mask, SceneDocument, SceneLayer, SceneLayout, ScenePreset, SceneRect};

const WIDTHS: (f64, f64) = (0.12, 0.5);
const RADII: (f64, f64) = (0.02, 0.5);
const FEATHERS: (f64, f64) = (0.0, 0.25);
const SHADOWS: (f64, f64) = (0.0, 1.0);
/// What corners get when they become round.
const FIRST_RADIUS: f64 = 0.12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Rectangle,
    Rounded,
    Circle,
}

impl Shape {
    fn of(layer: &SceneLayer) -> Self {
        match layer.mask {
            Mask::Circle => Self::Circle,
            Mask::Rect if layer.radius > 0.0 => Self::Rounded,
            Mask::Rect => Self::Rectangle,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Rounded => "rounded",
            Self::Circle => "circle",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [Self::Rectangle, Self::Rounded, Self::Circle]
            .into_iter()
            .find(|shape| shape.name() == name)
    }

    fn apply(self, layer: &mut SceneLayer) {
        match self {
            Self::Rectangle => {
                layer.mask = Mask::Rect;
                layer.radius = 0.0;
            }
            Self::Rounded => {
                layer.mask = Mask::Rect;
                if layer.radius <= 0.0 {
                    layer.radius = FIRST_RADIUS;
                }
            }
            Self::Circle => layer.mask = Mask::Circle,
        }
    }
}

/// What `scene_layer_edit` changes. What it does not say stays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Edit {
    shape: Option<Shape>,
    radius: Option<f64>,
    feather: Option<f64>,
    shadow: Option<f64>,
    size: Option<f64>,
    mirror: Option<bool>,
}

impl Edit {
    pub fn read(params: &Params) -> Answer<Self> {
        let number = |name: &str, (least, most): (f64, f64)| -> Answer<Option<f64>> {
            params
                .get(name)
                .map(|value| {
                    value
                        .as_f64()
                        .map(|number| number.clamp(least, most))
                        .ok_or_else(|| Failure::invalid(format!("{name} tiene que ser un número.")))
                })
                .transpose()
        };
        let shape = params
            .optional_text("mask")?
            .map(|name| {
                Shape::parse(name).ok_or_else(|| {
                    Failure::invalid("mask tiene que ser circle, rounded o rectangle.")
                })
            })
            .transpose()?;
        Ok(Self {
            shape,
            radius: number("radius", RADII)?,
            feather: number("feather", FEATHERS)?,
            shadow: number("shadow", SHADOWS)?,
            size: number("size", WIDTHS)?,
            mirror: params.optional_flag("mirror")?,
        })
    }

    /// `aspect` is the one of the active scene.
    pub fn apply(&self, document: &mut SceneDocument, aspect: f64) {
        for layer in document
            .scenes
            .iter_mut()
            .flat_map(|scene| &mut scene.layers)
        {
            if layer.source.is_camera()
                && let Some(mirror) = self.mirror
            {
                layer.mirror = mirror;
            }
            if layer.is_pip() {
                self.apply_to_pip(layer, aspect);
            }
        }
    }

    fn apply_to_pip(&self, layer: &mut SceneLayer, aspect: f64) {
        if let Some(shape) = self.shape {
            shape.apply(layer);
        }
        // In the others it means nothing, and a rectangle would stop being one.
        if let Some(radius) = self.radius
            && Shape::of(layer) == Shape::Rounded
        {
            layer.radius = radius;
        }
        if let Some(feather) = self.feather {
            layer.feather = feather;
        }
        if let Some(shadow) = self.shadow {
            layer.shadow = shadow;
        }
        if let Some(width) = self.size {
            layer.rect = resized(layer.rect, width, aspect);
        }
    }
}

/// Another width, as a fraction of the scene, with the proportion of the layer and in its corner.
fn resized(rect: SceneRect, width: f64, aspect: f64) -> SceneRect {
    let ratio = rect.height / rect.width.max(0.0001);
    let height = (width * ratio).min(1.0);
    let corner = SceneLayout::corner_of(rect);
    SceneLayout::move_to(
        SceneRect::new(0.0, 0.0, width.min(1.0), height),
        corner,
        aspect,
    )
}

pub(super) fn aspect(scene: &ScenePreset) -> f64 {
    let size = scene.canvas();
    if size.height > 0.0 {
        size.width / size.height
    } else {
        16.0 / 9.0
    }
}

/// `layer` of the state: the PiP of the active scene, or of the first that has one.
pub(super) fn view(document: &SceneDocument, active: &str) -> Value {
    let pip = document
        .scene(active)
        .and_then(ScenePreset::pip)
        .or_else(|| document.scenes.iter().find_map(ScenePreset::pip));
    let Some(pip) = pip else {
        return Value::Null;
    };
    let is_mirrored = mirror(document).unwrap_or_default();
    json!({
        "mask": Shape::of(pip).name(),
        "radius": pip.radius,
        "feather": pip.feather,
        "shadow": pip.shadow,
        "size": pip.rect.width,
        "mirror": is_mirrored,
    })
}

/// Whether the camera is seen as in a mirror; `None` when no scene has one. It needs no PiP.
pub(super) fn mirror(document: &SceneDocument) -> Option<bool> {
    let mut layers = document.scenes.iter().flat_map(|scene| &scene.layers);
    layers
        .find(|layer| layer.source.is_camera())
        .map(|layer| layer.mirror)
}

#[cfg(test)]
mod tests {
    use super::*;
    use stalker_scene::{SceneCorner, SceneStore};

    fn edit(params: Value) -> Answer<Edit> {
        let map = params.as_object().cloned().unwrap_or_default();
        Edit::read(&Params::new(&map, None))
    }

    fn edited(params: Value) -> Value {
        let mut document = SceneStore::defaults();
        edit(params).unwrap().apply(&mut document, 16.0 / 9.0);
        assert!(document.validate().is_ok());
        view(&document, "")
    }

    #[test]
    fn a_shape_gives_its_radius() {
        assert_eq!(edited(json!({}))["mask"], "rounded");
        assert_eq!(edited(json!({"mask": "rectangle"}))["radius"], 0.0);
        assert_eq!(edited(json!({"mask": "circle"}))["mask"], "circle");
        let mut document = SceneStore::defaults();
        for (mask, radius) in [("rectangle", 0.0), ("rounded", FIRST_RADIUS)] {
            edit(json!({"mask": mask}))
                .unwrap()
                .apply(&mut document, 16.0 / 9.0);
            assert_eq!(view(&document, "")["radius"], radius);
        }
    }

    #[test]
    fn a_radius_only_counts_with_round_corners() {
        assert_eq!(edited(json!({"radius": 0.3}))["radius"], 0.3);
        let layer = edited(json!({"mask": "rectangle", "radius": 0.3}));
        assert_eq!(layer["mask"], "rectangle");
        assert_eq!(layer["radius"], 0.0);
    }

    #[test]
    fn what_is_out_of_range_stays_at_the_end() {
        let layer = edited(json!({"radius": 2, "feather": 9, "shadow": -1, "size": 0.9}));
        assert_eq!(layer["radius"], 0.5);
        assert_eq!(layer["feather"], 0.25);
        assert_eq!(layer["shadow"], 0.0);
        assert_eq!(layer["size"], 0.5);
        for wrong in [
            json!({"mask": "star"}),
            json!({"size": "grande"}),
            json!({"mirror": 1}),
        ] {
            assert_eq!(edit(wrong).unwrap_err().code, "invalid_params");
        }
    }

    #[test]
    fn a_new_size_keeps_the_proportion_and_the_corner() {
        let before = SceneRect::new(0.72, 0.70, 0.25, 0.25);
        let after = resized(before, 0.4, 16.0 / 9.0);
        assert_eq!((after.width, after.height), (0.4, 0.4));
        assert_eq!(SceneLayout::corner_of(after), SceneCorner::BottomRight);
        assert!((after.y - 0.57).abs() < 1e-9);
        assert!((after.x + after.width - (1.0 - 0.03 * 9.0 / 16.0)).abs() < 1e-9);
    }

    #[test]
    fn the_mirror_turns_every_camera() {
        assert_eq!(edited(json!({}))["mirror"], true);
        let mut document = SceneStore::defaults();
        edit(json!({"mirror": false}))
            .unwrap()
            .apply(&mut document, 1.0);
        let layers = document.scenes.iter().flat_map(|scene| &scene.layers);
        assert!(layers.clone().any(|layer| layer.source.is_camera()));
        assert!(layers.clone().all(|layer| !layer.mirror));
    }

    #[test]
    fn without_a_pip_there_is_no_layer() {
        let mut document = SceneStore::defaults();
        document.scenes.retain(|scene| scene.pip().is_none());
        assert_eq!(view(&document, ""), Value::Null);
    }
}
