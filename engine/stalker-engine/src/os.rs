//! The little the engine asks of Windows by itself: free space, staying awake, its parent, and being told that it
//! has to close. The crate has no bindings of its own, so what it calls is declared here.

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDiskFreeSpaceExW(
        folder: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
    fn SetThreadExecutionState(flags: u32) -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
    fn SetConsoleCtrlHandler(handler: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        extended_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        parameter: *mut c_void,
    ) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, first: usize, second: isize) -> isize;
    fn GetMessageW(message: *mut Message, window: Handle, first: u32, last: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn ShutdownBlockReasonCreate(window: Handle, reason: *const u16) -> i32;
    fn ShutdownBlockReasonDestroy(window: Handle) -> i32;
}

/// `WNDCLASSW`. Windows is who reads it.
#[allow(dead_code)]
#[repr(C)]
struct WindowClass {
    style: u32,
    procedure: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

/// `MSG`. Windows is who reads it.
#[allow(dead_code)]
#[repr(C)]
struct Message {
    window: Handle,
    message: u32,
    first: usize,
    second: isize,
    time: u32,
    x: i32,
    y: i32,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// What this person can still write on the volume of `folder`, with their quota.
pub(crate) fn free_bytes(folder: &Path) -> Option<i64> {
    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available = 0_u64;
    // SAFETY: the path ends in 0 and `available` outlives the call; the other two are optional.
    let read =
        unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), &mut available, null_mut(), null_mut()) };
    (read != 0).then(|| i64::try_from(available).unwrap_or(i64::MAX))
}

const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
const ES_CONTINUOUS: u32 = 0x8000_0000;

/// While it lives, the computer does not sleep by itself. It belongs to the thread that made it, and is dropped
/// there: a raw pointer keeps it from being sent.
pub(crate) struct Awake(std::marker::PhantomData<*const ()>);

impl Awake {
    pub fn new() -> Self {
        // SAFETY: the call only takes flags.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self(std::marker::PhantomData)
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

const SYNCHRONIZE: u32 = 0x0010_0000;
const INFINITE: u32 = u32::MAX;

/// The process that started the engine.
pub(crate) struct Parent(Handle);

// SAFETY: a kernel handle can be used and closed from any thread.
unsafe impl Send for Parent {}

impl Parent {
    /// Fails when it is already gone, also if another process has its number now.
    pub fn open(pid: u32) -> io::Result<Self> {
        // SAFETY: the call takes no pointers; the handle is owned by the value.
        let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let parent = Self(handle);
        let start = |pid| nu9ve_ipc::process(pid).map(|process| process.start_us);
        if start(pid) > start(std::process::id()) {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(parent)
    }

    /// Returns when it ends.
    pub fn wait(&self) {
        // SAFETY: the handle is open while the value lives.
        unsafe { WaitForSingleObject(self.0, INFINITE) };
    }
}

impl Drop for Parent {
    fn drop(&mut self) {
        // SAFETY: an owned handle, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// What to do when Windows asks to close. It returns once everything is saved, if `must_finish`: Windows ends the
/// process as soon as its handler returns.
type OnClose = Box<dyn Fn(bool) + Send + Sync>;

static ON_CLOSE: OnceLock<OnClose> = OnceLock::new();

fn close(must_finish: bool) {
    if let Some(on_close) = ON_CLOSE.get() {
        on_close(must_finish);
    }
}

/// Calls `on_close` when the console closes, the Windows session ends or someone asks the process to end. Once per
/// process.
pub(crate) fn watch_closing(on_close: OnClose) {
    if ON_CLOSE.set(on_close).is_err() {
        return;
    }
    // SAFETY: the handler is a function of this program and lives as long as it.
    unsafe { SetConsoleCtrlHandler(console_event, 1) };
    // Without the window the console's events still arrive, and the parent's end too.
    let _ = std::thread::Builder::new()
        .name("stalker-session-end".to_owned())
        .spawn(run_window);
}

const CTRL_CLOSE_EVENT: u32 = 2;

/// Windows calls it on a thread of its own.
unsafe extern "system" fn console_event(event: u32) -> i32 {
    // Ctrl+C and Ctrl+Break do not end a process that handles them.
    close(event >= CTRL_CLOSE_EVENT);
    1
}

const WM_CLOSE: u32 = 0x0010;
const WM_QUERYENDSESSION: u32 = 0x0011;
const WM_ENDSESSION: u32 = 0x0016;

/// A process that uses windows is not told of the end of the session through the console, only through a top-level
/// window: this one is never shown.
fn run_window() {
    let name = wide("StalkerEngineSession");
    // SAFETY: the class and its name outlive the calls, the procedure is a function of this program, and the
    // messages are read on the thread that made the window.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WindowClass {
            style: 0,
            procedure: window_event,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu: null(),
            name: name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        let window = CreateWindowExW(
            0,
            name.as_ptr(),
            name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        if window.is_null() {
            return;
        }
        let mut message = Message {
            window: null_mut(),
            message: 0,
            first: 0,
            second: 0,
            time: 0,
            x: 0,
            y: 0,
        };
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn window_event(
    window: Handle,
    message: u32,
    first: usize,
    second: isize,
) -> isize {
    match message {
        // Without a reason Windows ends the process a few seconds later; with it, it shows it and asks the person.
        WM_QUERYENDSESSION => {
            let reason = wide("Stalker está guardando la grabación.");
            // SAFETY: the window is the one that got the message, and the text is copied.
            unsafe { ShutdownBlockReasonCreate(window, reason.as_ptr()) };
            1
        }
        WM_ENDSESSION => {
            if first != 0 {
                close(true);
            }
            // SAFETY: as above.
            unsafe { ShutdownBlockReasonDestroy(window) };
            0
        }
        WM_CLOSE => {
            close(false);
            0
        }
        // SAFETY: the same arguments Windows passed.
        _ => unsafe { DefWindowProcW(window, message, first, second) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_space_is_the_volumes() {
        let folder = tempfile::tempdir().unwrap();
        assert!(free_bytes(folder.path()).unwrap() > 0);
        assert_eq!(free_bytes(&folder.path().join("no está")), None);
    }

    #[test]
    fn a_process_that_is_gone_is_nobodys_parent() {
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "exit"])
            .spawn()
            .unwrap();
        // This process started before its child: the order of a number that was used again.
        assert!(Parent::open(child.id()).is_err());
        child.wait().unwrap();
        assert!(Parent::open(std::process::id()).is_ok());
    }
}
