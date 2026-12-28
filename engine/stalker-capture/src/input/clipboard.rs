//! The clipboard, on a thread with a window that only receives messages. The app that copied may have to render
//! its content when somebody reads it, so nothing else waits for this thread.

use super::signal::{Outbox, Signal};
use crate::clock::{self, Epoch};
use crate::{Error, Result, code, com};
use stalker_events::{
    CopiedFile, MAXIMUM_LISTED_FILES, Platform, Snapshot, is_concealed,
    windows::standard_format_name,
};
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use windows::Win32::Foundation::{HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, OpenClipboard, RemoveClipboardFormatListener,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG,
    PostThreadMessageW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLIPBOARDUPDATE, WM_QUIT,
};
use windows::core::w;

/// Asks for a read: `wparam` is 1 for a paste and `lparam` the time to answer with.
const READ: u32 = WM_APP + 1;
/// The app that copied may still have it open when Windows announces the change.
const TRIES: u32 = 10;
const WAIT: Duration = Duration::from_millis(15);
/// Longer texts, in units of UTF-16, are counted up to here.
const LONGEST_TEXT: usize = 8 << 20;
/// In the clipboard history only with a value other than 0. The log takes the mark as present when it is 0.
const HISTORY_MARK: &str = "CanIncludeInClipboardHistory";

pub(super) struct ClipboardWatch {
    thread: u32,
}

impl ClipboardWatch {
    pub fn start(outbox: Outbox, epoch: Epoch) -> Result<Self> {
        let (ready, started) = channel();
        std::thread::Builder::new()
            .name("stalker-input-clipboard".to_owned())
            .spawn(move || run(&outbox, epoch, &ready))
            .map_err(|error| wrong(&error.to_string()))?;
        let thread = started
            .recv()
            .map_err(|_| wrong("el hilo terminó"))?
            .map_err(|error| {
                com::failed(code::CAPTURE, "No se pudo vigilar el portapapeles", &error)
            })?;
        Ok(Self { thread })
    }

    /// The answer arrives as [`Signal::ClipboardRead`] with the same time. False when nobody will answer.
    pub fn read(&self, t: i64, paste: bool) -> bool {
        // SAFETY: plain values. It fails only when the thread already ended.
        unsafe {
            PostThreadMessageW(
                self.thread,
                READ,
                WPARAM(usize::from(paste)),
                LPARAM(t as isize),
            )
        }
        .is_ok()
    }
}

impl Drop for ClipboardWatch {
    /// It does not wait for the thread, which may be waiting for the app that copied.
    fn drop(&mut self) {
        // SAFETY: plain values. It fails only when the thread already ended.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

fn wrong(detail: &str) -> Error {
    Error::new(
        code::CAPTURE,
        format!("No se pudo vigilar el portapapeles: {detail}."),
    )
}

fn run(outbox: &Outbox, epoch: Epoch, ready: &Sender<windows::core::Result<u32>>) {
    // SAFETY: a class of the system and constants. The window belongs to this thread, which destroys it.
    let created = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("Stalker"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    };
    let window = match created {
        Ok(window) => window,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    // SAFETY: a window of this thread.
    if let Err(error) = unsafe { AddClipboardFormatListener(window) } {
        let _ = ready.send(Err(error));
    } else {
        // SAFETY: takes nothing. The window already gave this thread its queue of messages.
        let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
        attend(window, outbox, epoch);
        // SAFETY: the listener added above.
        let _ = unsafe { RemoveClipboardFormatListener(window) };
    }
    // SAFETY: a window of this thread, not used again.
    let _ = unsafe { DestroyWindow(window) };
}

fn attend(window: HWND, outbox: &Outbox, epoch: Epoch) {
    let mut message = MSG::default();
    // SAFETY: the output outlives the call. 0 is the end and -1 an error.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_CLIPBOARDUPDATE => outbox.send(Signal::ClipboardChanged {
                t: epoch.micros(clock::now()),
            }),
            READ => outbox.send(Signal::ClipboardRead {
                t: message.lParam.0 as i64,
                paste: message.wParam.0 != 0,
                snapshot: read(window),
            }),
            // SAFETY: a message that Windows just gave.
            _ => {
                unsafe { DispatchMessageW(&message) };
            }
        }
    }
}

/// The clipboard, open for this thread. Dropping it lets others use it.
struct OpenedClipboard;

impl OpenedClipboard {
    fn new(window: HWND) -> Option<Self> {
        for attempt in 0..TRIES {
            if attempt > 0 {
                std::thread::sleep(WAIT);
            }
            // SAFETY: a window of this thread.
            if unsafe { OpenClipboard(Some(window)) }.is_ok() {
                return Some(Self);
            }
        }
        None
    }
}

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        // SAFETY: this thread opened it.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Plain values only, and of content marked as hidden nothing but its marks.
fn read(window: HWND) -> Option<Snapshot> {
    let _opened = OpenedClipboard::new(window)?;
    let types = types();
    if is_concealed(Platform::Windows, &types) {
        return Some(Snapshot {
            types,
            ..Snapshot::default()
        });
    }
    let has = |name: &str| types.iter().any(|other| other == name);
    let files = if has("CF_HDROP") { files() } else { Vec::new() };
    let text = (files.is_empty() && has("CF_UNICODETEXT"))
        .then(text)
        .flatten();
    Some(Snapshot { types, text, files })
}

fn types() -> Vec<String> {
    let mut types = Vec::new();
    let mut format = 0;
    loop {
        // SAFETY: the clipboard is open; 0 asks for the first and each format for the next.
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            return types;
        }
        let Some(name) = format_name(format) else {
            continue;
        };
        if name != HISTORY_MARK || forbids_history(format) {
            types.push(name);
        }
    }
}

fn format_name(format: u32) -> Option<String> {
    if let Some(name) = standard_format_name(format) {
        return Some(name.to_owned());
    }
    let mut buffer = [0_u16; 256];
    // SAFETY: the buffer outlives the call. A format without a name gives 0.
    let length = unsafe { GetClipboardFormatNameW(format, &mut buffer) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(com::text(&buffer[..length]))
}

/// A mark that cannot be read counts as one that forbids it.
fn forbids_history(format: u32) -> bool {
    with_units::<u32, _>(format, 1, |units| {
        units.first().is_none_or(|value| *value == 0)
    })
    .unwrap_or(true)
}

/// Copies nothing: `use_units` sees at most `limit` units of the content while it is locked.
fn with_units<T: Copy, R>(
    format: u32,
    limit: usize,
    use_units: impl FnOnce(&[T]) -> R,
) -> Option<R> {
    // SAFETY: the clipboard is open, and it keeps the ownership of the block.
    let block = HGLOBAL(unsafe { GetClipboardData(format) }.ok()?.0);
    // SAFETY: a block of the clipboard, unlocked below.
    let start = unsafe { GlobalLock(block) };
    if start.is_null() {
        return None;
    }
    // SAFETY: the block is locked.
    let count = unsafe { GlobalSize(block) } / size_of::<T>();
    // SAFETY: the block has at least those bytes, stays locked during the call, and is aligned to 8 or more.
    let result = use_units(unsafe {
        std::slice::from_raw_parts(start.cast_const().cast::<T>(), count.min(limit))
    });
    // SAFETY: locked above. Its answer says whether it is still locked, not whether it worked.
    let _ = unsafe { GlobalUnlock(block) };
    Some(result)
}

fn text() -> Option<String> {
    with_units::<u16, _>(u32::from(CF_UNICODETEXT.0), LONGEST_TEXT, com::text)
}

/// Names only. Whether each is a folder is looked up just for those the log lists.
fn files() -> Vec<CopiedFile> {
    // SAFETY: the clipboard is open, and it keeps the ownership of the list.
    let Ok(list) = (unsafe { GetClipboardData(u32::from(CF_HDROP.0)) }) else {
        return Vec::new();
    };
    let list = HDROP(list.0);
    // SAFETY: a list of the clipboard; this index asks for the count.
    let count = unsafe { DragQueryFileW(list, u32::MAX, None) };
    (0..count)
        .map(|index| {
            // SAFETY: the same list. Without a buffer it answers with the length.
            let length = unsafe { DragQueryFileW(list, index, None) } as usize;
            let mut path = vec![0_u16; length + 1];
            // SAFETY: the buffer outlives the call and has room for the final NUL.
            unsafe { DragQueryFileW(list, index, Some(&mut path)) };
            let is_listed = (index as usize) < MAXIMUM_LISTED_FILES;
            copied_file(&com::text(&path), is_listed)
        })
        .collect()
}

fn copied_file(path: &str, is_listed: bool) -> CopiedFile {
    let path = Path::new(path);
    let name = path.file_name().map_or_else(
        // A whole drive.
        || path.to_string_lossy().trim_end_matches('\\').to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    CopiedFile {
        name,
        directory: is_listed && path.is_dir(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_file_keeps_its_name_and_not_its_path() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Clips");
        std::fs::create_dir(&path).unwrap();
        let expected = |directory| CopiedFile {
            name: "Clips".to_owned(),
            directory,
        };
        assert_eq!(copied_file(&path.to_string_lossy(), true), expected(true));
        assert_eq!(copied_file(&path.to_string_lossy(), false), expected(false));
        assert_eq!(copied_file(r"C:\", false).name, "C:");
    }

    #[test]
    fn formats_have_the_names_that_the_log_compares() {
        assert_eq!(
            format_name(u32::from(CF_HDROP.0)).as_deref(),
            Some("CF_HDROP")
        );
        assert_eq!(format_name(0), None);
    }
}
