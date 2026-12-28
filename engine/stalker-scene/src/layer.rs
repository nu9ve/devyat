use crate::Problem;
use crate::fields::{Fields, merge};
use crate::json::number;
use crate::names::named;
use serde_json::{Map, Value};

/// Where a layer's picture comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SceneSourceRef {
    /// A display by its stable id; `None` is the main one.
    Screen { display: Option<String> },
    /// A camera by the system's unique id; `None` is the default one.
    Camera { unique_id: Option<String> },
    /// A generated background: `black`, `canvas` or a color `#rrggbb`.
    Background { id: String },
}

impl SceneSourceRef {
    const KINDS: [&'static str; 3] = ["screen", "camera", "background"];

    pub fn is_camera(&self) -> bool {
        matches!(self, Self::Camera { .. })
    }

    fn read(fields: &mut Fields) -> Result<Self, Problem> {
        let mut found = None;
        for kind in Self::KINDS {
            if let Some(nested) = fields.nested(kind)?
                && found.replace((kind, nested)).is_some()
            {
                found = None;
                break;
            }
        }
        let Some((kind, mut nested)) = found else {
            let place = fields.place();
            return Err(Problem::Unreadable(format!(
                "{place} necesita un solo tipo de fuente"
            )));
        };
        let source = match kind {
            "screen" => Self::Screen {
                display: nested.optional("display")?,
            },
            "camera" => Self::Camera {
                unique_id: nested.optional("uniqueID")?,
            },
            _ => Self::Background {
                id: nested.required("id")?,
            },
        };
        fields.keep(kind, nested);
        Ok(source)
    }

    /// The name of its kind, and its fields.
    fn json(&self) -> (&'static str, Map<String, Value>) {
        let (kind, name, value) = match self {
            Self::Screen { display } => ("screen", "display", display.as_deref()),
            Self::Camera { unique_id } => ("camera", "uniqueID", unique_id.as_deref()),
            Self::Background { id } => ("background", "id", Some(id.as_str())),
        };
        let fields = value
            .map(|value| (name.to_owned(), Value::from(value)))
            .into_iter()
            .collect();
        (kind, fields)
    }
}

/// A rectangle in 0…1 of the scene, from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl SceneRect {
    pub const FULL: Self = Self::new(0.0, 0.0, 1.0, 1.0);

    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub(crate) fn is_valid(self) -> bool {
        self.sides().iter().all(|side| side.is_finite())
            && self.width > 0.0
            && self.height > 0.0
            && self.x >= 0.0
            && self.y >= 0.0
            && self.x + self.width <= 1.000_001
            && self.y + self.height <= 1.000_001
    }

    fn sides(self) -> [f64; 4] {
        [self.x, self.y, self.width, self.height]
    }
}

named! {
    /// In clockwise order.
    pub enum SceneCorner {
        TopLeft = "topLeft",
        TopRight = "topRight",
        BottomRight = "bottomRight",
        BottomLeft = "bottomLeft",
    }
}

impl SceneCorner {
    pub fn clockwise(self) -> Self {
        match self {
            Self::TopLeft => Self::TopRight,
            Self::TopRight => Self::BottomRight,
            Self::BottomRight => Self::BottomLeft,
            Self::BottomLeft => Self::TopLeft,
        }
    }

    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }
}

named! {
    /// How the source fills the layer: cropped, or whole with bands.
    pub enum Fit {
        Fill = "fill",
        Fit = "fit",
    }
}

named! {
    /// `pip` is what the PiP actions move and hide.
    pub enum Role {
        Pip = "pip",
    }
}

named! {
    /// The layer's outline. A circle makes the layer square on its own corner and crops the source to it.
    pub enum Mask {
        Rect = "rect",
        Circle = "circle",
    }
}

named! {
    /// How a scene comes in.
    pub enum Transition {
        Cut = "cut",
        Fade = "fade",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneLayer {
    pub source: SceneSourceRef,
    pub rect: SceneRect,
    pub fit: Fit,
    pub role: Option<Role>,
    /// Corner radius as a fraction of the layer's shorter side (0…0.5).
    pub radius: f64,
    pub mirror: bool,
    pub opacity: f64,
    pub mask: Mask,
    /// Soft edge, as a fraction of the layer's shorter side (0…0.25): 0 is a sharp edge.
    pub feather: f64,
    /// Strength of the drop shadow (0…1): 0 is none.
    pub shadow: f64,
    /// Fields of the file this version does not know. They are written back.
    pub extra: Map<String, Value>,
}

impl SceneLayer {
    /// The whole frame, filled, without effects.
    pub fn new(source: SceneSourceRef) -> Self {
        Self {
            source,
            rect: SceneRect::FULL,
            fit: Fit::Fill,
            role: None,
            radius: 0.0,
            mirror: false,
            opacity: 1.0,
            mask: Mask::Rect,
            feather: 0.0,
            shadow: 0.0,
            extra: Map::new(),
        }
    }

    pub fn is_pip(&self) -> bool {
        self.role == Some(Role::Pip)
    }

    /// Radius, opacity, soft edge and shadow are in range.
    pub(crate) fn has_valid_values(&self) -> bool {
        (0.0..=0.5).contains(&self.radius)
            && (0.0..=1.0).contains(&self.opacity)
            && (0.0..=0.25).contains(&self.feather)
            && (0.0..=1.0).contains(&self.shadow)
    }

    pub(crate) fn read(value: Value, place: &str) -> Result<Self, Problem> {
        let mut fields = Fields::new(value, place)?;
        let Some(mut source) = fields.nested("source")? else {
            return Err(Problem::Unreadable(format!("falta {place}.source")));
        };
        let mut layer = Self::new(SceneSourceRef::read(&mut source)?);
        fields.keep("source", source);
        if let Some([x, y, width, height]) = fields.optional::<[f64; 4]>("rect")? {
            layer.rect = SceneRect::new(x, y, width, height);
        }
        layer.fit = fields.optional("fit")?.unwrap_or(layer.fit);
        layer.role = fields.optional("role")?;
        layer.radius = fields.optional("radius")?.unwrap_or(layer.radius);
        layer.mirror = fields.optional("mirror")?.unwrap_or(layer.mirror);
        layer.opacity = fields.optional("opacity")?.unwrap_or(layer.opacity);
        layer.mask = fields.optional("mask")?.unwrap_or(layer.mask);
        layer.feather = fields.optional("feather")?.unwrap_or(layer.feather);
        layer.shadow = fields.optional("shadow")?.unwrap_or(layer.shadow);
        layer.extra = fields.rest();
        Ok(layer)
    }

    /// Effects with their default value are not written, so older readers see what they know.
    pub fn json(&self) -> Value {
        let (kind, source) = self.source.json();
        let mut known = Map::new();
        let mut put = |name: &str, value: Value| {
            known.insert(name.to_owned(), value);
        };
        put(
            "source",
            Value::Object(Map::from_iter([(kind.to_owned(), Value::Object(source))])),
        );
        put("rect", self.rect.sides().into_iter().map(number).collect());
        put("fit", Value::from(self.fit.as_str()));
        if let Some(role) = self.role {
            put("role", Value::from(role.as_str()));
        }
        if self.radius != 0.0 {
            put("radius", number(self.radius));
        }
        if self.mirror {
            put("mirror", Value::from(true));
        }
        if self.opacity != 1.0 {
            put("opacity", number(self.opacity));
        }
        if self.mask != Mask::Rect {
            put("mask", Value::from(self.mask.as_str()));
        }
        if self.feather != 0.0 {
            put("feather", number(self.feather));
        }
        if self.shadow != 0.0 {
            put("shadow", number(self.shadow));
        }
        let mut extra = self.extra.clone();
        // What was not known of another kind of source does not follow a change of source.
        if let Some(Value::Object(source)) = extra.get_mut("source") {
            for other in SceneSourceRef::KINDS {
                if other != kind {
                    source.remove(other);
                }
            }
        }
        merge(extra, known)
    }
}
