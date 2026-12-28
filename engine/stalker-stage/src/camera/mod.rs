//! The cameras of the computer: which there are, whether Windows lets Stalker use them, and the one that is open.

mod callback;
mod format;
mod reader;
mod watch;

use crate::texture::Latest;
use crate::win::{MediaFoundation, describe, join_apartment, or, spawn, take_string};
use crate::{Result, lock};
use reader::{Reader, Told, attributes};
use stalker_capture::d3d::Device;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
pub(crate) use watch::Watch;
use windows::Security::Authorization::AppCapabilityAccess::{
    AppCapability, AppCapabilityAccessStatus,
};
use windows::Win32::Foundation::{
    E_ACCESSDENIED, ERROR_BUSY, ERROR_DEVICE_NOT_CONNECTED, ERROR_NO_SYSTEM_RESOURCES,
    ERROR_SHARING_VIOLATION,
};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_E_HW_MFT_FAILED_START_STREAMING,
    MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
    MFEnumDeviceSources,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, HRESULT, HSTRING, PWSTR};

const NO_ACCESS: &str =
    "Sin permiso de cámara: concédelo en Configuración › Privacidad y seguridad › Cámara.";
const NONE: &str = "No hay cámara conectada.";
const MISSING: &str = "La cámara elegida no está conectada.";

/// A connected camera. Its id is the one Windows gives to the device: it stays the same while it is connected to the
/// same port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraInfo {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraAccess {
    Allowed,
    Denied,
    /// Windows does not say it for a program that is not packaged. Opening the camera is what tells.
    Unknown,
}

/// What Windows says now, without opening anything or showing a dialog.
pub fn access() -> CameraAccess {
    if join_apartment().is_err() {
        return CameraAccess::Unknown;
    }
    AppCapability::Create(&HSTRING::from("webcam"))
        .and_then(|capability| capability.CheckAccess())
        .map_or(CameraAccess::Unknown, |status| match status {
            AppCapabilityAccessStatus::Allowed => CameraAccess::Allowed,
            AppCapabilityAccessStatus::DeniedByUser | AppCapabilityAccessStatus::DeniedBySystem => {
                CameraAccess::Denied
            }
            _ => CameraAccess::Unknown,
        })
}

/// The connected cameras, in the order of Windows. It turns none on.
pub fn cameras() -> Result<Vec<CameraInfo>> {
    list().map_err(or("No se pudieron buscar las cámaras"))
}

fn list() -> windows::core::Result<Vec<CameraInfo>> {
    let _media = MediaFoundation::start()?;
    let attributes = attributes(1)?;
    let (mut found, mut count) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0);
    // SAFETY: constant keys, and outputs that outlive the call.
    unsafe {
        attributes.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        MFEnumDeviceSources(&attributes, &mut found, &mut count)?;
    }
    if found.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: Windows made a list of `count` devices. Each is taken out of it once, and then the list is freed.
    let devices: Vec<IMFActivate> = unsafe {
        let devices = std::slice::from_raw_parts_mut(found, count as usize)
            .iter_mut()
            .filter_map(Option::take)
            .collect();
        CoTaskMemFree(Some(found.cast_const().cast()));
        devices
    };
    Ok(devices
        .iter()
        .filter_map(|device| {
            let id = text(
                device,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            )?;
            let name = text(device, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "Cámara".to_owned());
            Some(CameraInfo { id, name })
        })
        .collect())
}

fn text(device: &IMFActivate, key: &GUID) -> Option<String> {
    let (mut raw, mut length) = (PWSTR::null(), 0);
    // SAFETY: a live device and outputs that outlive the call. The string is ours, and it is freed once.
    unsafe {
        device.GetAllocatedString(key, &mut raw, &mut length).ok()?;
        take_string(raw)
    }
}

/// The camera to use by default: the one that was chosen while it is connected, or the first.
pub fn chosen<'a>(cameras: &'a [CameraInfo], wanted: Option<&str>) -> Option<&'a CameraInfo> {
    wanted
        .and_then(|id| by_id(cameras, id))
        .or_else(|| cameras.first())
}

fn by_id<'a>(cameras: &'a [CameraInfo], id: &str) -> Option<&'a CameraInfo> {
    cameras
        .iter()
        .find(|camera| camera.id.eq_ignore_ascii_case(id))
}

/// The camera a layer asks for, or why there is none. One that names a camera waits for it.
pub(crate) fn for_layer<'a>(
    cameras: &'a [CameraInfo],
    unique_id: Option<&str>,
    default: Option<&str>,
) -> std::result::Result<&'a CameraInfo, &'static str> {
    match unique_id {
        Some(id) => by_id(cameras, id).ok_or(MISSING),
        None => chosen(cameras, default).ok_or(NONE),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CameraStatus {
    Opening,
    On,
    /// It is off. It says whether trying again later may help; otherwise it waits for a camera to be connected.
    Failed {
        problem: String,
        is_worth_retrying: bool,
    },
}

enum Word {
    Stop,
    /// From the reader of that attempt.
    Told(u32, Told),
}

/// A camera that is on, or about to be. Opening and closing one takes up to seconds, so it has its own thread.
pub(crate) struct Camera {
    pub id: String,
    pub latest: Arc<Latest>,
    status: Arc<Mutex<CameraStatus>>,
    words: Sender<Word>,
    thread: JoinHandle<()>,
}

impl Camera {
    /// `before` are cameras that are closing: it waits for them, since one of them may be this one.
    pub fn start(
        device: &Device,
        info: &CameraInfo,
        before: Vec<JoinHandle<()>>,
        changed: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self> {
        let latest = Arc::new(Latest::new(device));
        let status = Arc::new(Mutex::new(CameraStatus::Opening));
        let (words, heard) = channel();
        let task = Task {
            device: device.clone(),
            info: info.clone(),
            latest: Arc::clone(&latest),
            status: Arc::clone(&status),
            words: words.clone(),
            changed,
        };
        let thread = spawn("stalker-camera", move || {
            for camera in before {
                let _ = camera.join();
            }
            task.run(&heard);
        })?;
        Ok(Self {
            id: info.id.clone(),
            latest,
            status,
            words,
            thread,
        })
    }

    pub fn status(&self) -> CameraStatus {
        lock(&self.status).clone()
    }

    /// Tells it to close and does not wait: the camera is off when the thread ends.
    pub fn leave(self) -> JoinHandle<()> {
        // When its thread already ended there is nobody to tell.
        let _ = self.words.send(Word::Stop);
        self.thread
    }
}

struct Task {
    device: Device,
    info: CameraInfo,
    latest: Arc<Latest>,
    status: Arc<Mutex<CameraStatus>>,
    words: Sender<Word>,
    changed: Arc<dyn Fn() + Send + Sync>,
}

impl Task {
    fn run(self, heard: &Receiver<Word>) {
        if access() == CameraAccess::Denied {
            self.set(failure(E_ACCESSDENIED, &self.info.name));
            return;
        }
        // First with the conversion in the graphics card, and without it if its driver cannot.
        for (attempt, graphics) in [(0, Some(&self.device)), (1, None)] {
            if heard.try_iter().any(|word| matches!(word, Word::Stop)) {
                return;
            }
            let words = self.words.clone();
            let told = move |told| {
                let _ = words.send(Word::Told(attempt, told));
            };
            let mut has_started = false;
            let failed = match Reader::open(&self.info.id, graphics, &self.latest, told) {
                Err(error) => error.code(),
                Ok(reader) => {
                    self.set(CameraStatus::On);
                    let ending = loop {
                        match heard.recv() {
                            Ok(Word::Told(from, _)) if from != attempt => {}
                            Ok(Word::Told(_, Told::Started)) => has_started = true,
                            Ok(Word::Told(_, Told::Failed(code))) => break Some(code),
                            Ok(Word::Stop) | Err(_) => break None,
                        }
                    };
                    drop(reader);
                    match ending {
                        Some(code) => code,
                        None => return,
                    }
                }
            };
            let may_be_the_card = graphics.is_some() && !has_started && !is_the_camera(failed);
            if !may_be_the_card {
                self.set(failure(failed, &self.info.name));
                return;
            }
        }
    }

    fn set(&self, status: CameraStatus) {
        *lock(&self.status) = status;
        (self.changed)();
    }
}

fn is_busy(code: HRESULT) -> bool {
    [
        MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
        MF_E_HW_MFT_FAILED_START_STREAMING,
        ERROR_BUSY.to_hresult(),
        ERROR_SHARING_VIOLATION.to_hresult(),
        ERROR_NO_SYSTEM_RESOURCES.to_hresult(),
    ]
    .contains(&code)
}

fn is_gone(code: HRESULT) -> bool {
    [
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
        ERROR_DEVICE_NOT_CONNECTED.to_hresult(),
    ]
    .contains(&code)
}

/// The failure has nothing to do with how the picture is converted.
fn is_the_camera(code: HRESULT) -> bool {
    code == E_ACCESSDENIED || is_busy(code) || is_gone(code)
}

fn failure(code: HRESULT, name: &str) -> CameraStatus {
    let problem = if code == E_ACCESSDENIED {
        NO_ACCESS.to_owned()
    } else if is_gone(code) {
        MISSING.to_owned()
    } else if is_busy(code) {
        format!("Otra app está usando {name}. Ciérrala y la cámara se enciende sola.")
    } else {
        let error = windows::core::Error::from_hresult(code);
        format!("No se pudo abrir {name}: {}", describe(&error))
    };
    CameraStatus::Failed {
        problem,
        is_worth_retrying: !is_gone(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_FAIL;

    fn camera(id: &str) -> CameraInfo {
        CameraInfo {
            id: id.to_owned(),
            name: format!("Cámara {id}"),
        }
    }

    #[test]
    fn the_default_camera_is_the_chosen_one_or_the_first() {
        let both = [camera("uno"), camera("dos")];
        let id = |wanted| chosen(&both, wanted).map(|camera| camera.id.as_str());
        assert_eq!(id(Some("dos")), Some("dos"));
        assert_eq!(id(Some("DOS")), Some("dos"));
        assert_eq!(id(Some("tres")), Some("uno"));
        assert_eq!(id(None), Some("uno"));
        assert_eq!(chosen(&[], Some("uno")), None);
    }

    #[test]
    fn a_layer_that_names_a_camera_waits_for_it() {
        let both = [camera("uno"), camera("dos")];
        let found = |id, default| for_layer(&both, id, default).map(|camera| camera.id.as_str());
        assert_eq!(found(Some("dos"), Some("uno")), Ok("dos"));
        assert_eq!(found(Some("tres"), Some("uno")), Err(MISSING));
        assert_eq!(found(None, Some("dos")), Ok("dos"));
        assert_eq!(for_layer(&[], None, Some("dos")), Err(NONE));
    }

    #[test]
    fn each_failure_says_what_to_do() {
        let of = |code| match failure(code, "HD Webcam") {
            CameraStatus::Failed {
                problem,
                is_worth_retrying,
            } => (problem, is_worth_retrying),
            other => panic!("{other:?}"),
        };
        assert_eq!(of(E_ACCESSDENIED), (NO_ACCESS.to_owned(), true));
        assert_eq!(
            of(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED),
            (MISSING.to_owned(), false)
        );
        let busy = of(MF_E_HW_MFT_FAILED_START_STREAMING);
        assert!(busy.0.starts_with("Otra app está usando HD Webcam"));
        assert!(busy.1);
        let other = of(E_FAIL).0;
        assert!(other.starts_with("No se pudo abrir HD Webcam: "), "{other}");
        assert!(is_the_camera(E_ACCESSDENIED) && !is_the_camera(E_FAIL));
    }
}
