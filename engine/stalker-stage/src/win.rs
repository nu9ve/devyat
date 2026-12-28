//! What every module needs from Windows: COM, Media Foundation and the text of an error.

use crate::{Error, Result, code};
use std::sync::OnceLock;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
};
use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL, MFShutdown, MFStartup};
use windows::Win32::System::Com::{CoIncrementMTAUsage, CoTaskMemFree};
use windows::core::{Error as WindowsError, PWSTR, Result as WindowsResult};

/// Keeps the multithreaded apartment alive for the life of the process, so every thread of the scene is in it.
pub(crate) fn join_apartment() -> WindowsResult<()> {
    static JOINED: OnceLock<WindowsResult<()>> = OnceLock::new();
    JOINED
        // SAFETY: the call takes nothing; its cookie is dropped on purpose, since the usage is never undone.
        .get_or_init(|| unsafe { CoIncrementMTAUsage() }.map(|_| ()))
        .clone()
}

/// Media Foundation, started while this lives.
pub(crate) struct MediaFoundation(());

impl MediaFoundation {
    pub fn start() -> WindowsResult<Self> {
        join_apartment()?;
        // SAFETY: `Drop` pairs it with `MFShutdown`.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }?;
        Ok(Self(()))
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        // SAFETY: pairs the `MFStartup` of `start`.
        let _ = unsafe { MFShutdown() };
    }
}

/// An error for the person, with what Windows said. A lost device has its own code wherever it shows up.
pub(crate) fn failed(what: &str, error: &WindowsError) -> Error {
    let code = if is_device_lost(error) {
        stalker_capture::code::DEVICE_LOST
    } else {
        code::SCENE
    };
    Error::new(code, format!("{what}: {}", describe(error)))
}

/// [`failed`] as `result.map_err(or("No se pudo…"))?`.
pub(crate) fn or(what: &str) -> impl FnOnce(WindowsError) -> Error {
    move |error| failed(what, &error)
}

/// For an interface that a call said it gave, and did not.
pub(crate) fn given<T>(made: Option<T>) -> WindowsResult<T> {
    made.ok_or_else(WindowsError::empty)
}

fn is_device_lost(error: &WindowsError) -> bool {
    [
        DXGI_ERROR_DEVICE_REMOVED,
        DXGI_ERROR_DEVICE_RESET,
        DXGI_ERROR_DEVICE_HUNG,
    ]
    .contains(&error.code())
}

/// What Windows says of it, as the end of a sentence.
pub(crate) fn describe(error: &WindowsError) -> String {
    let message = error.message();
    let message = message.trim().trim_end_matches('.');
    let number = error.code().0;
    if message.is_empty() {
        format!("error 0x{number:08X}.")
    } else {
        format!("{message} (0x{number:08X}).")
    }
}

/// Copies a string that the caller must free with `CoTaskMemFree`, and frees it.
///
/// # Safety
/// `raw` is null, or a NUL-terminated string from the COM allocator that nobody else frees.
pub(crate) unsafe fn take_string(raw: PWSTR) -> Option<String> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: not null, and NUL-terminated by this function's contract.
    let copy = String::from_utf16_lossy(unsafe { raw.as_wide() });
    // SAFETY: it came from the COM allocator and is not used again.
    unsafe { CoTaskMemFree(Some(raw.0.cast_const().cast())) };
    Some(copy)
}

/// Runs `work` in a thread of its own.
pub(crate) fn spawn<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<std::thread::JoinHandle<T>> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(work)
        .map_err(|error| {
            Error::new(
                code::SCENE,
                format!("No se pudo iniciar un hilo de la escena: {error}."),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_FAIL;

    #[test]
    fn a_lost_device_keeps_its_code() {
        let error = |code| failed("No se pudo", &WindowsError::from_hresult(code));
        assert_eq!(
            error(DXGI_ERROR_DEVICE_REMOVED).code,
            stalker_capture::code::DEVICE_LOST
        );
        let other = error(E_FAIL);
        assert_eq!(other.code, code::SCENE);
        assert!(other.message.starts_with("No se pudo: "));
        assert!(other.message.contains("0x80004005"));
    }
}
