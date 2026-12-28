//! The app in front: its names, and whether its input can or may be seen.

use super::pipeline::FrontApp;
use crate::{apps, com};
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{Owned, PWSTR};

/// Windows of Windows that ask for a password, or stand before the one that does. They are hidden even if the
/// person takes them off the exclusions.
const CREDENTIALS: [&str; 4] = [
    "credentialuibroker.exe",
    "consent.exe",
    "logonui.exe",
    "lockapp.exe",
];
/// Draws the frame of the apps from the Store.
const FRAME_HOST: &str = "applicationframehost.exe";
/// An app from the Store puts its content in the frame a moment after the frame is in front.
const FRAME_TRIES: u32 = 6;
const FRAME_WAIT: Duration = Duration::from_millis(20);

/// The window in front, or 0 while it changes.
pub(super) fn window() -> isize {
    // SAFETY: takes nothing.
    unsafe { GetForegroundWindow() }.0 as isize
}

/// The process of a window, as it is: the frame's for an app from the Store. 0 when it is gone.
pub(super) fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: the output outlives the call; a window that no longer exists leaves it at 0.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

/// Knows the privileges of this process, which are compared with those of each app.
pub(super) struct FrontReader {
    own_integrity: u32,
}

impl FrontReader {
    pub fn new() -> Self {
        // One that cannot tell counts as an ordinary app, 0x2000.
        Self {
            own_integrity: integrity(std::process::id()).unwrap_or(0x2000),
        }
    }

    /// The app of a window, or `None` when the window is already gone. It can take some ms: never in a hook.
    pub fn read(&self, window: isize) -> Option<FrontApp> {
        let mut process = apps::window_process(window)?;
        let mut executable = executable(process);
        for _ in 0..FRAME_TRIES {
            if executable.as_deref() != Some(FRAME_HOST) {
                break;
            }
            std::thread::sleep(FRAME_WAIT);
            process = apps::window_process(window)?;
            executable = self::executable(process);
        }
        let identity = apps::of_process(process);
        // One that Windows does not let us look at is not ours to log either.
        let elevated = identity.is_none()
            || integrity(process).is_none_or(|integrity| integrity > self.own_integrity);
        let asks_credentials = executable
            .as_deref()
            .is_some_and(|name| CREDENTIALS.contains(&name));
        let (id, name) = identity.map_or((None, None), |app| (Some(app.id), Some(app.name)));
        Some(FrontApp {
            process,
            id,
            executable,
            name,
            elevated,
            asks_credentials,
        })
    }
}

fn open(process: u32) -> Option<Owned<HANDLE>> {
    // SAFETY: the handle is new, and `Owned` closes it once.
    unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)
            .ok()
            .map(|handle| Owned::new(handle))
    }
}

/// The name of the executable, in lowercase. [`apps::AppIdentity`] has it only for apps without a package.
fn executable(process: u32) -> Option<String> {
    let process = open(process)?;
    let mut buffer = vec![0_u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer has the length it says and outlives the call.
    unsafe {
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    let path = com::text(&buffer[..length as usize]);
    let name = Path::new(&path).file_name()?;
    Some(name.to_string_lossy().to_lowercase())
}

/// The integrity level of a process. Windows hides from the hooks the input of those above this one.
fn integrity(process: u32) -> Option<u32> {
    let process = open(process)?;
    let mut token = HANDLE::default();
    // SAFETY: the output outlives the call, and `Owned` closes the new handle once.
    let token = unsafe {
        OpenProcessToken(*process, TOKEN_QUERY, &mut token).ok()?;
        Owned::new(token)
    };
    // The label and the identifier it points to, in units aligned for both.
    let mut buffer = [0_u64; 16];
    let mut length = 0;
    // SAFETY: the buffer has the size it says and outlives the call.
    unsafe {
        GetTokenInformation(
            *token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut length,
        )
    }
    .ok()?;
    // SAFETY: Windows filled the buffer with a label whose identifier is inside of it, and the last of its
    // parts is the level.
    unsafe {
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let count = *GetSidSubAuthorityCount(label.Label.Sid);
        let last = u32::from(count).checked_sub(1)?;
        Some(*GetSidSubAuthority(label.Label.Sid, last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_not_above_itself() {
        let own = std::process::id();
        let level = integrity(own).unwrap();
        assert!(level >= 0x1000, "{level:#x}");
        let path = std::env::current_exe().unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        assert_eq!(executable(own), Some(name));
        assert_eq!(FrontReader::new().own_integrity, level);
    }

    #[test]
    fn a_window_that_does_not_exist_has_no_app() {
        assert_eq!(FrontReader::new().read(0), None);
        assert_eq!(process_of(HWND::default()), 0);
    }

    #[test]
    #[ignore = "mira la app que está al frente"]
    fn the_app_in_front_has_a_name() {
        let app = FrontReader::new().read(window()).unwrap();
        println!("{app:?}");
        assert!(app.executable.is_some());
    }
}
