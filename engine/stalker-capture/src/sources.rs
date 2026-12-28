//! What can be recorded now, and the sources that a preset resolves to.

use crate::apps::{self, AppIdentity};
use crate::desktop::{self, OpenWindow};
use crate::displays::{self, Monitor};
use crate::geometry::{PixelRect, PointRect, Screen, arrange};
use crate::{Error, Result, code};
use stalker_session::{
    CaptureMode, CaptureRegion, Real, RecordingPreset, ScreenGeometry, ScreenTarget,
    video_dimensions,
};
use std::collections::HashMap;

pub use crate::displays::use_physical_pixels;

/// Points that a region may stick out of its display: with scales such as 1.25, a region drawn to the edge does
/// not divide exactly.
const TOLERANCE: f64 = 1.0;

/// A connected display.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// `HMONITOR`. It changes when displays are reconnected; [`Display::id`] does not.
    pub handle: isize,
    /// What `displayUUID` stores: the path of the monitor's device.
    pub id: String,
    pub name: String,
    pub pixels: PixelRect,
    /// Its place among the displays in points, with the main one at (0, 0).
    pub points: PointRect,
    /// Physical pixels per point.
    pub scale: f64,
    pub is_primary: bool,
}

impl Display {
    /// Name and size, as the list of sources shows it.
    pub fn label(&self) -> String {
        let main = if self.is_primary { " · principal" } else { "" };
        let PointRect { width, height, .. } = self.points;
        format!(
            "{} · {} × {} pt{main}",
            self.name,
            width.round(),
            height.round()
        )
    }
}

/// A window that can be recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// `HWND`.
    pub handle: isize,
    pub title: String,
    pub app: AppIdentity,
    pub process: u32,
    pub pixels: PixelRect,
    pub points: PointRect,
    /// Scale of the display it is on.
    pub scale: f64,
}

impl Window {
    pub fn label(&self) -> String {
        format!("{} — {}", self.app.name, self.title)
    }
}

/// What Windows.Graphics.Capture opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureItem {
    /// An `HMONITOR`.
    Display(isize),
    /// An `HWND`.
    Window(isize),
}

/// A source ready to be captured, and how the manifest describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureTarget {
    pub item: CaptureItem,
    /// The region inside the display, in pixels. `None` records the whole source.
    pub crop: Option<PixelRect>,
    /// What is recorded, in pixels of the desktop. The input log normalizes positions with it.
    pub bounds: PixelRect,
    /// Label, size of the video and geometry in points.
    pub screen: ScreenTarget,
}

/// The sources of a preset. The first screen is the primary.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolution {
    pub screens: Vec<CaptureTarget>,
    /// `source` of the manifest.
    pub label: String,
    pub main_display: Display,
}

/// The displays and windows of an instant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sources {
    /// The main display first.
    pub displays: Vec<Display>,
    /// Sorted by app and title.
    pub windows: Vec<Window>,
}

impl Sources {
    pub fn current() -> Self {
        let mut sources = Self::displays_only();
        let mut known = HashMap::new();
        sources.windows = desktop::recordable()
            .into_iter()
            .filter_map(|window| {
                let app = known
                    .entry(window.process)
                    .or_insert_with_key(|process| apps::of_process(*process))
                    .clone()?;
                Some(sources.window(window, app))
            })
            .collect();
        sources
            .windows
            .sort_by_cached_key(|window| window.label().to_lowercase());
        sources
    }

    /// Without looking at the windows, which costs more.
    pub fn displays_only() -> Self {
        Self {
            displays: place(displays::connected()),
            windows: Vec::new(),
        }
    }

    /// What a preset needs: windows only when it records one.
    pub fn for_preset(preset: &RecordingPreset) -> Self {
        if preset.capture_mode == CaptureMode::Window {
            Self::current()
        } else {
            Self::displays_only()
        }
    }

    /// The apps with a window that can be recorded, once each and by name.
    pub fn apps(&self) -> Vec<AppIdentity> {
        let mut apps: Vec<AppIdentity> = self
            .windows
            .iter()
            .map(|window| window.app.clone())
            .collect();
        apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
        apps.dedup_by(|next, kept| next.id == kept.id);
        apps
    }

    pub fn main_display(&self) -> Result<&Display> {
        self.displays
            .iter()
            .find(|display| display.is_primary)
            .or_else(|| self.displays.first())
            .ok_or_else(|| Error::new(code::CAPTURE, "No se encontró la pantalla principal."))
    }

    /// The sources of a preset, with the same choices and messages as on the Mac.
    ///
    /// A preview shows only the primary, and for a region its whole display: the region is drawn on top.
    pub fn resolve(&self, preset: &RecordingPreset, for_preview: bool) -> Result<Resolution> {
        let main_display = self.main_display()?.clone();
        let maximum = preset.maximum_dimension;
        if preset.capture_mode == CaptureMode::Window {
            let window = self.preset_window(preset)?;
            return Ok(Resolution {
                label: format!("window:{} — {}", window.app.id, window.title),
                screens: vec![window_target(window, maximum)?],
                main_display,
            });
        }
        let primary = self.display(preset.display_uuid.as_deref())?;
        let mut screens = Vec::new();
        if preset.capture_mode == CaptureMode::Region && !for_preview {
            screens.push(region_target(primary, &preset.region, maximum)?);
        } else {
            screens.push(display_target(primary, maximum)?);
        }
        if !for_preview {
            let mut used = vec![primary.handle];
            for id in preset.active_additional_displays() {
                let display = self.display(Some(id))?;
                if !used.contains(&display.handle) {
                    used.push(display.handle);
                    screens.push(display_target(display, maximum)?);
                }
            }
        }
        Ok(Resolution {
            label: format!("display:{}", primary.id),
            screens,
            main_display,
        })
    }

    fn display(&self, id: Option<&str>) -> Result<&Display> {
        let Some(id) = id else {
            return self.main_display();
        };
        self.displays
            .iter()
            .find(|display| display.id == id)
            .ok_or_else(|| {
                Error::new(
                    code::CAPTURE,
                    "Una pantalla del preset no está conectada. Selecciona otra explícitamente.",
                )
            })
    }

    fn preset_window(&self, preset: &RecordingPreset) -> Result<&Window> {
        let mut matches = self.windows.iter().filter(|window| {
            preset.window_application_bundle_id.as_ref() == Some(&window.app.id)
                && preset.window_title.as_ref() == Some(&window.title)
        });
        match (matches.next(), matches.next()) {
            (Some(window), None) => Ok(window),
            _ => Err(Error::new(
                code::CAPTURE,
                "La ventana guardada no está disponible o es ambigua. Selecciona una ventana nuevamente.",
            )),
        }
    }

    fn window(&self, window: OpenWindow, app: AppIdentity) -> Window {
        let display = self
            .displays
            .iter()
            .find(|display| display.handle == window.display)
            .or_else(|| self.displays.first());
        let scale = display.map_or(1.0, |display| display.scale);
        // Its corner counts from the display's, since each display has its own scale.
        let (pixels, points) =
            display.map_or_else(Default::default, |display| (display.pixels, display.points));
        Window {
            handle: window.handle,
            title: window.title,
            app,
            process: window.process,
            pixels: window.bounds,
            points: PointRect {
                x: points.x + f64::from(window.bounds.x - pixels.x) / scale,
                y: points.y + f64::from(window.bounds.y - pixels.y) / scale,
                width: f64::from(window.bounds.width) / scale,
                height: f64::from(window.bounds.height) / scale,
            },
            scale,
        }
    }
}

fn place(monitors: Vec<Monitor>) -> Vec<Display> {
    let screens: Vec<Screen> = monitors
        .iter()
        .map(|monitor| Screen {
            pixels: monitor.bounds,
            scale: monitor.scale,
            is_primary: monitor.is_primary,
        })
        .collect();
    monitors
        .into_iter()
        .zip(arrange(&screens))
        .zip(1..)
        .map(|((monitor, points), number)| Display {
            handle: monitor.handle,
            id: monitor.id,
            name: if monitor.name.is_empty() {
                format!("Pantalla {number}")
            } else {
                monitor.name
            },
            pixels: monitor.bounds,
            points,
            scale: monitor.scale,
            is_primary: monitor.is_primary,
        })
        .collect()
}

fn target(
    label: String,
    recorded: PixelRect,
    points: PointRect,
    scale: f64,
    maximum: i64,
) -> Result<ScreenTarget> {
    let (width, height) = video_dimensions(
        f64::from(recorded.width),
        f64::from(recorded.height),
        maximum,
    )?;
    Ok(ScreenTarget {
        label,
        width,
        height,
        geometry: ScreenGeometry {
            display_uuid: None,
            x: Real(points.x),
            y: Real(points.y),
            width: Real(points.width),
            height: Real(points.height),
            point_pixel_scale: Real(scale),
        },
    })
}

fn window_target(window: &Window, maximum: i64) -> Result<CaptureTarget> {
    Ok(CaptureTarget {
        item: CaptureItem::Window(window.handle),
        crop: None,
        bounds: window.pixels,
        screen: target(
            window.label(),
            window.pixels,
            window.points,
            window.scale,
            maximum,
        )?,
    })
}

fn display_target(display: &Display, maximum: i64) -> Result<CaptureTarget> {
    let mut screen = target(
        display.name.clone(),
        display.pixels,
        display.points,
        display.scale,
        maximum,
    )?;
    screen.geometry.display_uuid = Some(display.id.clone());
    Ok(CaptureTarget {
        item: CaptureItem::Display(display.handle),
        crop: None,
        bounds: display.pixels,
        screen,
    })
}

fn region_target(display: &Display, region: &CaptureRegion, maximum: i64) -> Result<CaptureTarget> {
    let (x, y, width, height) = (region.x.0, region.y.0, region.width.0, region.height.0);
    let outside = || {
        Error::new(
            code::INVALID_CONFIGURATION,
            "La región está fuera de los límites de la pantalla elegida.",
        )
    };
    if x + width > display.points.width + TOLERANCE
        || y + height > display.points.height + TOLERANCE
    {
        return Err(outside());
    }
    let pixels = |points: f64| (points * display.scale).round() as i32;
    let whole = PixelRect::new(0, 0, display.pixels.width, display.pixels.height);
    let crop = PixelRect::new(pixels(x), pixels(y), pixels(width), pixels(height))
        .intersection(&whole)
        .ok_or_else(outside)?;
    let points = PointRect {
        x: display.points.x + x,
        y: display.points.y + y,
        width,
        height,
    };
    let label = format!("{} · región", display.name);
    let mut screen = target(label, crop, points, display.scale, maximum)?;
    screen.geometry.display_uuid = Some(display.id.clone());
    Ok(CaptureTarget {
        item: CaptureItem::Display(display.handle),
        crop: Some(crop),
        bounds: PixelRect::new(
            display.pixels.x + crop.x,
            display.pixels.y + crop.y,
            crop.width,
            crop.height,
        ),
        screen,
    })
}
