//! Which cameras there are, told again each time one is connected or leaves. Nothing asks in between.

use super::{CameraInfo, cameras};
use crate::Result;
use crate::win::spawn;
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_0, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
    CM_Register_Notification, CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Media::KernelStreaming::KSCATEGORY_VIDEO_CAMERA;

/// A camera is said to be there before it can be listed, and one with several parts is said several times.
const SETTLING: Duration = Duration::from_millis(400);

pub(crate) struct Watch {
    registration: Option<HCMNOTIFICATION>,
    /// Boxed, since Windows keeps its address. `None` once the thread was told to end.
    changes: Option<Box<Sender<()>>>,
    thread: Option<JoinHandle<()>>,
}

// SAFETY: the registration is only a handle that any thread may close, and `Drop` is the only one that does.
unsafe impl Send for Watch {}

impl Watch {
    /// Calls `tell` from a thread of its own: once at the start, and after each change.
    pub fn start(tell: impl Fn(Vec<CameraInfo>) + Send + 'static) -> Result<Self> {
        let (changes, waiting) = channel();
        let thread = spawn("stalker-cameras", move || run(&waiting, tell))?;
        let mut watch = Self {
            registration: None,
            changes: Some(Box::new(changes)),
            thread: Some(thread),
        };
        watch.register();
        Ok(watch)
    }

    /// If Windows refuses, a new camera is seen when the interface asks which there are.
    fn register(&mut self) {
        let Some(changes) = &self.changes else {
            return;
        };
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                    ClassGuid: KSCATEGORY_VIDEO_CAMERA,
                },
            },
            ..Default::default()
        };
        let context: *const Sender<()> = &raw const **changes;
        let mut registration = HCMNOTIFICATION::default();
        // SAFETY: the filter and the output outlive the call; the sender outlives the registration, which `Drop`
        // closes first.
        let result = unsafe {
            CM_Register_Notification(
                &filter,
                Some(context.cast()),
                Some(changed),
                &mut registration,
            )
        };
        if result == CR_SUCCESS {
            self.registration = Some(registration);
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(registration) = self.registration.take() {
            // SAFETY: a live registration. It returns when no call to `changed` is running.
            let _ = unsafe { CM_Unregister_Notification(registration) };
        }
        self.changes = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(changes: &Receiver<()>, tell: impl Fn(Vec<CameraInfo>)) {
    loop {
        // One that cannot be listed is as good as none.
        tell(cameras().unwrap_or_default());
        if changes.recv().is_err() {
            return;
        }
        while changes.recv_timeout(SETTLING).is_ok() {}
    }
}

unsafe extern "system" fn changed(
    _registration: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    _data: *const CM_NOTIFY_EVENT_DATA,
    _size: u32,
) -> u32 {
    let is_change = [
        CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
        CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL,
    ]
    .contains(&action);
    if is_change {
        // SAFETY: the context is the sender of `register`, alive while the registration is.
        let changes = unsafe { &*context.cast::<Sender<()>>() };
        // Without a thread there is nobody to tell.
        let _ = changes.send(());
    }
    ERROR_SUCCESS.0
}
