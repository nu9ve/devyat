//! The computer stays awake and lets Stalker go first while it records, and what is recorded is closed if it is put to
//! sleep anyway.

use crate::clock::TICKS_PER_SECOND;
use std::ffi::c_void;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, PowerClearRequest, PowerCreateRequest,
    PowerRegisterSuspendResumeNotification, PowerRequestSystemRequired, PowerSetRequest,
    PowerUnregisterSuspendResumeNotification,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass, NORMAL_PRIORITY_CLASS,
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0, SetPriorityClass,
};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMSUSPEND};
use windows::core::{PWSTR, w};

/// Keeps the computer from sleeping by itself. The screen may still turn off, as on the Mac.
pub(super) struct Awake(isize);

impl Awake {
    /// `None` when Windows refuses: the recording goes on, with the sleep the person has set.
    pub fn start() -> Option<Self> {
        let reason = w!("Stalker está grabando");
        let context = REASON_CONTEXT {
            Version: 0,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(reason.0.cast_mut()),
            },
        };
        // SAFETY: the context and its text, which Windows only reads, outlive the call.
        let request = unsafe { PowerCreateRequest(&context) }.ok()?;
        let awake = Self(request.0 as isize);
        // SAFETY: a live request, which `awake` closes.
        unsafe { PowerSetRequest(request, PowerRequestSystemRequired) }.ok()?;
        Some(awake)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        let request = HANDLE(self.0 as *mut c_void);
        // SAFETY: the request of `start`, closed once. Closing it also takes it back.
        unsafe {
            let _ = PowerClearRequest(request, PowerRequestSystemRequired);
            let _ = CloseHandle(request);
        }
    }
}

/// The whole process goes before the others, as the user initiated queues of the Mac: the picture passes through threads
/// of Windows and of the graphics driver too, and with the processor full of something else none of them would get it
/// in time. Sound has its own class, above this one.
pub(super) struct Ahead(());

impl Ahead {
    /// `None` when it already has another priority: somebody chose it.
    pub fn start() -> Option<Self> {
        // SAFETY: the handle is of this process and needs no closing.
        let is_raised = unsafe {
            let process = GetCurrentProcess();
            GetPriorityClass(process) == NORMAL_PRIORITY_CLASS.0
                && SetPriorityClass(process, ABOVE_NORMAL_PRIORITY_CLASS).is_ok()
        };
        is_raised.then_some(Self(()))
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        // SAFETY: as in `start`.
        let _ = unsafe { SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS) };
    }
}

type OnSuspend = Box<dyn Fn() + Send + Sync>;

/// Calls back just before the computer sleeps. Windows waits about two seconds for it.
pub(super) struct SuspendWatch(isize);

impl SuspendWatch {
    pub fn start(on_suspend: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        // Both stay for the life of the process: Windows does not say whether a call may still be in progress
        // when the notice is taken back. They are a few bytes per recording, and `on_suspend` keeps nothing alive.
        let on_suspend: OnSuspend = Box::new(on_suspend);
        let on_suspend: &'static OnSuspend = Box::leak(Box::new(on_suspend));
        let parameters: &'static DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS =
            Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
                Callback: Some(on_power),
                Context: std::ptr::from_ref(on_suspend).cast_mut().cast(),
            }));
        let recipient = HANDLE(std::ptr::from_ref(parameters).cast_mut().cast());
        let mut registration = std::ptr::null_mut();
        // SAFETY: with this flag the recipient is a pointer to the parameters, which are never freed.
        let result = unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                recipient,
                &mut registration,
            )
        };
        result.is_ok().then(|| Self(registration as isize))
    }
}

impl Drop for SuspendWatch {
    fn drop(&mut self) {
        // SAFETY: the registration of `start`, taken back once.
        let _ = unsafe { PowerUnregisterSuspendResumeNotification(HPOWERNOTIFY(self.0)) };
    }
}

unsafe extern "system" fn on_power(
    context: *const c_void,
    kind: u32,
    _setting: *const c_void,
) -> u32 {
    if kind == PBT_APMSUSPEND {
        // SAFETY: `start` passed a closure that is never freed.
        let on_suspend = unsafe { &*context.cast::<OnSuspend>() };
        on_suspend();
    }
    0
}

// Declared here because the crate does not enable the module of `windows` that has it.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryUnbiasedInterruptTime(time: *mut u64) -> i32;
}

/// How long the computer has slept since it started, in ticks. It only matters how much it grows.
pub(super) fn time_asleep() -> i64 {
    let mut awake = 0;
    // SAFETY: the output outlives the call; the other takes nothing.
    let total = unsafe {
        if QueryUnbiasedInterruptTime(&mut awake) == 0 {
            return 0;
        }
        GetTickCount64()
    };
    (total * (TICKS_PER_SECOND as u64 / 1_000)).saturating_sub(awake) as i64
}
