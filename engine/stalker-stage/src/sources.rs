//! What the scene in use needs, on, and nothing else: its cameras, its displays and its pictures. One that fails
//! leaves the others as they are, and is tried again.

use crate::background::{color_or_black, picture};
use crate::camera::{Camera, CameraInfo, CameraStatus, for_layer};
use crate::compositor::{Fill, Fills};
use crate::image::Pixels;
use crate::own_window::OwnWindow;
use crate::texture::{DARK, Latest, Shared};
use crate::win::describe;
use crate::{Error, Result, lock};
use stalker_capture::d3d::Device;
use stalker_capture::geometry::PixelRect;
use stalker_capture::screen::{CapturedFrame, ScreenCapture, ScreenOptions, ScreenSink};
use stalker_capture::sources::{CaptureTarget, Sources as Displays};
use stalker_scene::{SceneSourceRef, Size};
use stalker_session::RecordingPreset;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// Between two tries of one that failed.
const RETRY: Duration = Duration::from_secs(3);
/// As on the Mac: what is shared in a call does not need more.
const SCREEN: ScreenOptions = ScreenOptions {
    frames_per_second: 30,
    shows_cursor: true,
};

/// What they are made with, the same for all.
pub(crate) struct Setting {
    pub device: Device,
    pub own_window: Arc<OwnWindow>,
    pub backgrounds: PathBuf,
    /// Something of a source changed besides its picture. It is called from any thread.
    pub changed: Arc<dyn Fn() + Send + Sync>,
}

/// What a scene asks for.
pub(crate) struct Wanted<'a> {
    pub sources: &'a HashSet<SceneSourceRef>,
    /// `None` until Windows says which there are.
    pub cameras: Option<&'a [CameraInfo]>,
    pub default_camera: Option<&'a str>,
}

pub(crate) struct Sources {
    setting: Setting,
    /// By the device: two layers may ask for the same one in two ways.
    cameras: Vec<Camera>,
    screens: Vec<Screen>,
    pictures: HashMap<String, Picture>,
    /// Which device is behind each layer.
    links: HashMap<SceneSourceRef, String>,
    /// Of those that could not even be found or started.
    missing: Vec<String>,
    /// A display is among those.
    is_screen_missing: bool,
    /// Cameras that are closing.
    leaving: Vec<JoinHandle<()>>,
    retry: Option<Instant>,
}

struct Screen {
    id: String,
    feed: Arc<Feed>,
    /// It holds the feed, and stops when it is dropped.
    _capture: ScreenCapture,
}

struct Picture {
    path: PathBuf,
    written: Option<SystemTime>,
    latest: Latest,
}

impl Sources {
    pub fn new(setting: Setting) -> Self {
        Self {
            setting,
            cameras: Vec::new(),
            screens: Vec::new(),
            pictures: HashMap::new(),
            links: HashMap::new(),
            missing: Vec::new(),
            is_screen_missing: false,
            leaving: Vec::new(),
            retry: None,
        }
    }

    /// Starts what is missing, stops what is not used, and starts again what failed.
    pub fn run(&mut self, wanted: &Wanted) {
        self.leaving.retain(|camera| !camera.is_finished());
        self.missing.clear();
        self.is_screen_missing = false;
        self.links.clear();
        self.run_cameras(wanted);
        self.run_screens(wanted);
        self.run_pictures(wanted);
        self.retry = self.has_failed().then(|| Instant::now() + RETRY);
    }

    fn run_cameras(&mut self, wanted: &Wanted) {
        let mut needed: Vec<CameraInfo> = Vec::new();
        for source in wanted.sources {
            let SceneSourceRef::Camera { unique_id } = source else {
                continue;
            };
            let Some(cameras) = wanted.cameras else {
                continue;
            };
            match for_layer(cameras, unique_id.as_deref(), wanted.default_camera) {
                Ok(camera) => {
                    self.links.insert(source.clone(), camera.id.clone());
                    if !needed.contains(camera) {
                        needed.push(camera.clone());
                    }
                }
                Err(problem) => self.missing.push(problem.to_owned()),
            }
        }
        for camera in std::mem::take(&mut self.cameras) {
            let has_failed = matches!(camera.status(), CameraStatus::Failed { .. });
            if has_failed || !needed.iter().any(|info| info.id == camera.id) {
                self.leaving.push(camera.leave());
            } else {
                self.cameras.push(camera);
            }
        }
        for info in needed {
            if self.cameras.iter().any(|camera| camera.id == info.id) {
                continue;
            }
            let before = std::mem::take(&mut self.leaving);
            let changed = Arc::clone(&self.setting.changed);
            match Camera::start(&self.setting.device, &info, before, changed) {
                Ok(camera) => self.cameras.push(camera),
                Err(error) => self.missing.push(error.message),
            }
        }
    }

    fn run_screens(&mut self, wanted: &Wanted) {
        let asked: Vec<&SceneSourceRef> = wanted
            .sources
            .iter()
            .filter(|source| matches!(source, SceneSourceRef::Screen { .. }))
            .collect();
        if asked.is_empty() {
            self.screens.clear();
            return;
        }
        let displays = Displays::displays_only();
        let mut needed: Vec<(String, CaptureTarget)> = Vec::new();
        for source in asked {
            let SceneSourceRef::Screen { display } = source else {
                continue;
            };
            match target(&displays, display.as_deref()) {
                Ok((id, target)) => {
                    self.links.insert(source.clone(), id.clone());
                    if !needed.iter().any(|(known, _)| *known == id) {
                        needed.push((id, target));
                    }
                }
                Err(error) => self.miss_screen(&error),
            }
        }
        self.screens.retain(|screen| {
            // One that moved in the desktop starts again, with its new place.
            screen.feed.problem().is_none()
                && needed
                    .iter()
                    .any(|(id, target)| *id == screen.id && target.bounds == screen.feed.bounds)
        });
        for (id, target) in needed {
            if self.screens.iter().any(|screen| screen.id == id) {
                continue;
            }
            let feed = Arc::new(Feed {
                latest: Latest::new(&self.setting.device),
                bounds: target.bounds,
                own_window: Arc::clone(&self.setting.own_window),
                patched: Mutex::default(),
                problem: Mutex::default(),
                changed: Arc::clone(&self.setting.changed),
            });
            let sink: Arc<dyn ScreenSink> = Arc::clone(&feed) as _;
            match ScreenCapture::start(&self.setting.device, &target, SCREEN, sink) {
                Ok(capture) => self.screens.push(Screen {
                    id,
                    feed,
                    _capture: capture,
                }),
                Err(error) => self.miss_screen(&error),
            }
        }
    }

    fn miss_screen(&mut self, error: &Error) {
        self.missing.push(screen_problem(error));
        self.is_screen_missing = true;
    }

    /// A picture that was written again since it was read is read again.
    fn run_pictures(&mut self, wanted: &Wanted) {
        let mut before = std::mem::take(&mut self.pictures);
        for source in wanted.sources {
            let SceneSourceRef::Background { id } = source else {
                continue;
            };
            let Some(path) = picture(&self.setting.backgrounds, id) else {
                continue;
            };
            let written = written(&path);
            let kept = before
                .remove(id)
                .filter(|picture| picture.path == path && picture.written == written);
            let picture = match kept {
                Some(picture) => Ok(picture),
                None => open(&self.setting.device, path, written),
            };
            match picture {
                Ok(picture) => {
                    self.pictures.insert(id.clone(), picture);
                }
                Err(error) => {
                    let reason = describe(&error);
                    self.missing
                        .push(format!("No se pudo abrir el fondo {id}: {reason}"));
                }
            }
        }
    }

    /// When [`Self::run`] is due again without any change of the scene.
    pub fn next_run(&self) -> Option<Instant> {
        self.retry
    }

    /// Sets when to try again, once something failed. Whoever is told of a change calls it.
    pub fn check(&mut self) {
        if self.retry.is_none() && self.has_failed() {
            self.retry = Some(Instant::now() + RETRY);
        }
    }

    fn has_failed(&self) -> bool {
        // Those that are not connected wait for Windows to say that they are.
        let has_camera = self.cameras.iter().any(|camera| {
            matches!(
                camera.status(),
                CameraStatus::Failed {
                    is_worth_retrying: true,
                    ..
                }
            )
        });
        has_camera
            || self.is_screen_missing
            || self.screens.iter().any(|it| it.feed.problem().is_some())
    }

    pub fn is_camera_on(&self) -> bool {
        self.cameras
            .iter()
            .any(|camera| camera.status() == CameraStatus::On)
    }

    /// Each one once, to tell the person.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = self.missing.clone();
        for camera in &self.cameras {
            if let CameraStatus::Failed { problem, .. } = camera.status() {
                problems.push(problem);
            }
        }
        problems.extend(self.screens.iter().filter_map(|it| it.feed.problem()));
        problems.sort();
        problems.dedup();
        problems
    }

    /// Goes up when any picture changes.
    pub fn revision(&self) -> u64 {
        let cameras = self.cameras.iter().map(|camera| camera.latest.revision());
        let screens = self
            .screens
            .iter()
            .map(|screen| screen.feed.latest.revision());
        cameras.chain(screens).sum()
    }

    /// What each source shows now. A camera or a display without a picture yet is dark gray.
    pub fn fills(&self, sources: &HashSet<SceneSourceRef>) -> Fills {
        sources
            .iter()
            .map(|source| {
                let (latest, color) = match source {
                    SceneSourceRef::Background { id } => (
                        self.pictures.get(id).map(|picture| &picture.latest),
                        color_or_black(id),
                    ),
                    SceneSourceRef::Camera { .. } => (self.camera(source), DARK),
                    SceneSourceRef::Screen { .. } => (self.screen(source), DARK),
                };
                let fill = latest.and_then(filled).unwrap_or(Fill::Color(color));
                (source.clone(), fill)
            })
            .collect()
    }

    fn camera(&self, source: &SceneSourceRef) -> Option<&Latest> {
        let id = self.links.get(source)?;
        self.cameras
            .iter()
            // A camera that failed does not leave its last picture there as if it were live.
            .find(|camera| camera.id == *id && camera.status() == CameraStatus::On)
            .map(|camera| &*camera.latest)
    }

    fn screen(&self, source: &SceneSourceRef) -> Option<&Latest> {
        let id = self.links.get(source)?;
        self.screens
            .iter()
            .find(|screen| screen.id == *id)
            .map(|screen| &screen.feed.latest)
    }
}

/// Returns with every camera off.
impl Drop for Sources {
    fn drop(&mut self) {
        self.screens.clear();
        self.leaving
            .extend(self.cameras.drain(..).map(Camera::leave));
        for camera in self.leaving.drain(..) {
            let _ = camera.join();
        }
    }
}

fn filled(latest: &Latest) -> Option<Fill> {
    let size: Size = latest.size()?;
    let view = latest.view()?;
    Some(Fill::Picture { view, size })
}

fn screen_problem(error: &Error) -> String {
    format!("No se pudo mostrar la pantalla: {}", error.message)
}

/// The whole of a display, or of the main one: also for one that is not here, as in a scenes.json of another computer.
fn target(displays: &Displays, id: Option<&str>) -> Result<(String, CaptureTarget)> {
    let main = &displays.main_display()?.id;
    let mut preset = RecordingPreset::new("Escena")?;
    let is_here = |id: &&str| displays.displays.iter().any(|it| it.id == *id);
    preset.display_uuid = Some(id.filter(is_here).unwrap_or(main).to_owned());
    let id = preset.display_uuid.clone().unwrap_or_default();
    let target = displays
        .resolve(&preset, true)?
        .screens
        .into_iter()
        .next()
        .ok_or_else(|| Error::new(crate::code::SCENE, "no hay ninguna."))?;
    Ok((id, target))
}

fn written(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn open(
    device: &Device,
    path: PathBuf,
    written: Option<SystemTime>,
) -> windows::core::Result<Picture> {
    let latest = Latest::new(device);
    latest.upload(&Pixels::open(&path)?.rows())?;
    Ok(Picture {
        path,
        written,
        latest,
    })
}

/// The pictures of one display, from the thread of its capture.
struct Feed {
    latest: Latest,
    /// The display, in pixels of the desktop.
    bounds: PixelRect,
    own_window: Arc<OwnWindow>,
    /// Where the scene window was in the last picture.
    patched: Mutex<Option<PixelRect>>,
    problem: Mutex<Option<String>>,
    changed: Arc<dyn Fn() + Send + Sync>,
}

impl Feed {
    fn problem(&self) -> Option<String> {
        lock(&self.problem).clone()
    }

    fn fail(&self, error: &Error) {
        *lock(&self.problem) = Some(screen_problem(error));
        (self.changed)();
    }

    /// The scene window inside the picture, in its pixels. While it moves, also where it was: the picture may be
    /// from a moment before.
    fn dark(&self) -> Vec<PixelRect> {
        let now = self.own_window.bounds();
        let before = std::mem::replace(&mut *lock(&self.patched), now);
        let Some(now) = now else {
            return Vec::new();
        };
        let mut dark = self.own_window.seen(now);
        if let Some(before) = before.filter(|before| *before != now) {
            dark.extend(self.own_window.seen(before));
        }
        dark.iter()
            .map(|rect| {
                PixelRect::new(
                    rect.x - self.bounds.x,
                    rect.y - self.bounds.y,
                    rect.width,
                    rect.height,
                )
            })
            .collect()
    }
}

impl ScreenSink for Feed {
    fn frame(&self, frame: CapturedFrame) {
        let picture = Shared {
            texture: frame.texture(),
            subresource: 0,
            width: frame.width().unsigned_abs(),
            height: frame.height().unsigned_abs(),
        };
        if let Err(error) = self.latest.take(&picture, &self.dark()) {
            self.fail(&crate::win::failed("No se pudo copiar la imagen", &error));
        }
    }

    fn ended(&self, error: Error) {
        self.fail(&error);
    }
}

/// None of these opens a camera or captures anything.
#[cfg(test)]
mod tests {
    use super::*;

    fn sources(folder: &Path) -> Option<Sources> {
        Some(Sources::new(Setting {
            device: Device::new().ok()?,
            own_window: Arc::default(),
            backgrounds: folder.to_path_buf(),
            changed: Arc::new(|| {}),
        }))
    }

    fn background(id: &str) -> SceneSourceRef {
        SceneSourceRef::Background { id: id.to_owned() }
    }

    #[test]
    fn a_background_is_a_color_or_a_picture_of_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let picture = Pixels {
            bytes: [255; 8 * 4 * 4].to_vec(),
            stride: 32,
            width: 8,
            height: 4,
        };
        let file = folder.path().join("oficina.jpg");
        std::fs::write(&file, picture.jpeg().unwrap().bytes).unwrap();
        std::fs::write(folder.path().join("rota.png"), b"no").unwrap();
        let Some(mut sources) = sources(folder.path()) else {
            return;
        };
        let wanted: HashSet<_> = ["#ff0000", "oficina", "rota", "otra"]
            .map(background)
            .into();
        sources.run(&Wanted {
            sources: &wanted,
            cameras: None,
            default_camera: None,
        });
        let fills = sources.fills(&wanted);
        assert!(matches!(
            fills[&background("#ff0000")],
            Fill::Color([1.0, 0.0, 0.0, 1.0])
        ));
        let Fill::Picture { size, .. } = fills[&background("oficina")] else {
            panic!("{fills:?}");
        };
        assert_eq!(size, Size::new(8.0, 4.0));
        for black in ["rota", "otra"] {
            assert!(matches!(
                fills[&background(black)],
                Fill::Color([0.0, 0.0, 0.0, 1.0])
            ));
        }
        let problems = sources.problems();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].starts_with("No se pudo abrir el fondo rota: "));
        assert_eq!(sources.next_run(), None);
    }

    #[test]
    fn a_camera_that_is_not_there_is_said_and_drawn_dark() {
        let folder = tempfile::tempdir().unwrap();
        let Some(mut sources) = sources(folder.path()) else {
            return;
        };
        let camera = SceneSourceRef::Camera { unique_id: None };
        let wanted = HashSet::from([camera.clone()]);
        // Windows did not answer yet: there is nothing to say.
        sources.run(&Wanted {
            sources: &wanted,
            cameras: None,
            default_camera: None,
        });
        assert!(sources.problems().is_empty());
        sources.run(&Wanted {
            sources: &wanted,
            cameras: Some(&[]),
            default_camera: None,
        });
        assert_eq!(sources.problems(), ["No hay cámara conectada."]);
        assert!(!sources.is_camera_on());
        assert!(matches!(sources.fills(&wanted)[&camera], Fill::Color(DARK)));
    }
}
