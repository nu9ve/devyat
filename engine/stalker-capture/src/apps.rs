//! Which app a process or a window belongs to: a stable id for presets and a name for the person.

use crate::com;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND, LPARAM};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetWindowThreadProcessId,
};
use windows::core::{BOOL, HSTRING, Owned, PWSTR};

/// Stalker's own programs. They are never offered as a source.
const OWN: [&str; 2] = ["stalker.exe", "stalker-engine.exe"];

/// An app. `id` is what a preset stores: the AppUserModelID of a packaged app, or the name of the executable in
/// lowercase (`chrome.exe`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AppIdentity {
    pub name: String,
    pub id: String,
}

/// The app of a process, or `None` when Windows does not let anyone look at it.
pub fn of_process(pid: u32) -> Option<AppIdentity> {
    let process = open(pid)?;
    let path = image_path(*process)?;
    let executable = file_name(&path);
    if let Some(id) = package_id(*process) {
        let name = shell_name(&id).unwrap_or_else(|| stem(&executable));
        return Some(AppIdentity { name, id });
    }
    let name = description(&path).unwrap_or_else(|| stem(&executable));
    Some(AppIdentity {
        name,
        id: executable.to_lowercase(),
    })
}

/// Whether the process is Stalker: this one, its interface or another engine.
pub fn is_own(pid: u32) -> bool {
    // SAFETY: takes nothing and cannot fail.
    if pid == unsafe { GetCurrentProcessId() } {
        return true;
    }
    open(pid)
        .and_then(|process| image_path(*process))
        .is_some_and(|path| is_own_name(&file_name(&path)))
}

fn is_own_name(executable: &str) -> bool {
    OWN.iter().any(|own| own.eq_ignore_ascii_case(executable))
}

/// The process behind a window. The frame of an app from the Store belongs to a program of Windows; the app is
/// the one that owns the content.
pub fn window_process(window: isize) -> Option<u32> {
    let window = HWND(window as *mut _);
    let frame = process_of(window)?;
    if class_name(window) != "ApplicationFrameWindow" {
        return Some(frame);
    }
    let mut content: Option<u32> = None;
    // SAFETY: `find_content` runs only during this call, while `content` is alive and nobody else uses it.
    let _ = unsafe {
        EnumChildWindows(
            Some(window),
            Some(find_content),
            LPARAM(&raw mut content as isize),
        )
    };
    Some(content.unwrap_or(frame))
}

unsafe extern "system" fn find_content(window: HWND, found: LPARAM) -> BOOL {
    if class_name(window) != "Windows.UI.Core.CoreWindow" {
        return true.into();
    }
    // SAFETY: `window_process` passes a pointer to its own `Option<u32>`, alive during the enumeration.
    unsafe { *(found.0 as *mut Option<u32>) = process_of(window) };
    false.into()
}

fn process_of(window: HWND) -> Option<u32> {
    let mut pid = 0;
    // SAFETY: the output outlives the call; a window that no longer exists gives 0.
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    (thread != 0 && pid != 0).then_some(pid)
}

pub(crate) fn class_name(window: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: the buffer outlives the call; a window that no longer exists gives an empty name.
    let length = unsafe { GetClassNameW(window, &mut buffer) };
    com::text(&buffer[..usize::try_from(length).unwrap_or(0)])
}

fn open(pid: u32) -> Option<Owned<HANDLE>> {
    // SAFETY: the handle is new, and `Owned` closes it once.
    unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .ok()
            .map(|handle| Owned::new(handle))
    }
}

fn image_path(process: HANDLE) -> Option<String> {
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer has the length it says and outlives the call.
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    Some(com::text(&buffer[..length as usize]))
}

/// The AppUserModelID that Windows gives to a packaged process.
fn package_id(process: HANDLE) -> Option<String> {
    let mut buffer = [0u16; 512];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer has the length it says and outlives the call.
    let result = unsafe {
        GetApplicationUserModelId(process, &mut length, Some(PWSTR(buffer.as_mut_ptr())))
    };
    let id = (result == ERROR_SUCCESS).then(|| com::text(&buffer))?;
    (!id.is_empty()).then_some(id)
}

/// The name in the Start menu.
fn shell_name(id: &str) -> Option<String> {
    com::join_apartment().ok()?;
    let path = HSTRING::from(format!(r"shell:AppsFolder\{id}"));
    // SAFETY: COM is ready, and the name comes from its allocator for the caller to free.
    let name = unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&path, None).ok()?;
        com::take_string(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)
    }?;
    named(&name)
}

/// The description inside the executable, which is the name Task Manager shows.
fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: the path outlives the call.
    let size = unsafe { GetFileVersionInfoSizeW(&path, None) };
    if size == 0 {
        return None;
    }
    // In units of 32 bits, the alignment of the block.
    let mut block = vec![0u32; (size as usize).div_ceil(4)];
    // SAFETY: the block has at least `size` bytes.
    unsafe { GetFileVersionInfoW(&path, None, size, block.as_mut_ptr().cast()) }.ok()?;
    let languages = version_value(&block, r"\VarFileInfo\Translation", 2)?;
    languages.as_chunks::<2>().0.iter().find_map(|language| {
        let key = format!(
            r"\StringFileInfo\{:04x}{:04x}\FileDescription",
            language[0], language[1]
        );
        named(&com::text(version_value(&block, &key, 1)?))
    })
}

/// A value of a version block as units of 16 bits. Windows counts text in those units and the rest in bytes, so
/// `reported_per_unit` is 1 or 2.
fn version_value<'a>(block: &'a [u32], key: &str, reported_per_unit: usize) -> Option<&'a [u16]> {
    let key = HSTRING::from(key);
    let mut start = std::ptr::null_mut();
    let mut length = 0;
    // SAFETY: a block that `GetFileVersionInfoW` filled; the outputs outlive the call.
    let found = unsafe { VerQueryValueW(block.as_ptr().cast(), &key, &mut start, &mut length) };
    if !found.as_bool() || start.is_null() || length == 0 {
        return None;
    }
    // SAFETY: Windows answers with a place inside `block`, aligned to 32 bits, and its length.
    Some(unsafe {
        std::slice::from_raw_parts(start.cast::<u16>(), length as usize / reported_per_unit)
    })
}

fn named(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn stem(executable: &str) -> String {
    Path::new(executable).file_stem().map_or_else(
        || executable.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_executable_names_its_app() {
        assert_eq!(file_name(r"C:\Program Files\App\Editor.exe"), "Editor.exe");
        assert_eq!(stem("Editor.exe"), "Editor");
        assert_eq!(named("  "), None);
        assert_eq!(named(" Editor "), Some("Editor".to_owned()));
    }

    #[test]
    fn stalker_never_offers_itself() {
        assert!(is_own_name("Stalker.exe"));
        assert!(is_own_name("stalker-engine.exe"));
        assert!(!is_own_name("chrome.exe"));
        assert!(is_own(std::process::id()));
    }

    #[test]
    fn this_process_has_the_name_of_its_executable() {
        let app = of_process(std::process::id()).unwrap();
        let executable = std::env::current_exe().unwrap();
        let name = executable.file_name().unwrap().to_string_lossy();
        assert_eq!(app.id, name.to_lowercase());
        assert!(!app.name.is_empty());
    }
}
