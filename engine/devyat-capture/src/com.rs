//! COM, text and errors shared by the modules that call Windows.

use crate::{Error, Result, code};
use std::sync::OnceLock;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
};
use windows::Win32::System::Com::{CoIncrementMTAUsage, CoTaskMemFree};
use windows::core::PWSTR;

/// Keeps the multithreaded apartment alive for the life of the process. Threads that never initialized COM are
/// then in it, among them the workers that Windows.Graphics.Capture and Media Foundation call back on.
pub(crate) fn join_apartment() -> Result<()> {
    static JOINED: OnceLock<windows::core::Result<()>> = OnceLock::new();
    JOINED
        // SAFETY: the call takes nothing; its cookie is dropped on purpose, since the usage is never undone.
        .get_or_init(|| unsafe { CoIncrementMTAUsage() }.map(|_| ()))
        .as_ref()
        .map_err(|error| failed(code::CAPTURE, "No se pudo iniciar COM", error))
        .copied()
}

/// An error for the person, with what Windows said. A lost device has its own code wherever it shows up.
pub(crate) fn failed(code: &str, what: &str, error: &windows::core::Error) -> Error {
    if is_device_lost(error) {
        return device_lost(error);
    }
    Error::new(code, format!("{what}: {}", describe(error)))
}

pub(crate) fn device_lost(error: &windows::core::Error) -> Error {
    Error::new(
        code::DEVICE_LOST,
        format!(
            "La tarjeta gráfica se reinició o dejó de responder: {}",
            describe(error)
        ),
    )
}

fn is_device_lost(error: &windows::core::Error) -> bool {
    [
        DXGI_ERROR_DEVICE_REMOVED,
        DXGI_ERROR_DEVICE_RESET,
        DXGI_ERROR_DEVICE_HUNG,
    ]
    .contains(&error.code())
}

fn describe(error: &windows::core::Error) -> String {
    let message = error.message();
    let message = message.trim().trim_end_matches('.');
    let number = error.code().0;
    if message.is_empty() {
        format!("error 0x{number:08X}.")
    } else {
        format!("{message} (0x{number:08X}).")
    }
}

/// UTF-16 up to its first NUL.
pub(crate) fn text(wide: &[u16]) -> String {
    let end = wide
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_text_ends_at_its_first_nul() {
        assert_eq!(text(&[72, 105, 0, 72]), "Hi");
        assert_eq!(text(&[72, 105]), "Hi");
        assert_eq!(text(&[]), "");
    }

    #[test]
    fn a_lost_device_keeps_its_code() {
        let lost = windows::core::Error::from_hresult(DXGI_ERROR_DEVICE_REMOVED);
        assert_eq!(failed(code::WRITER, "X", &lost).code, code::DEVICE_LOST);
        let other = windows::core::Error::from_hresult(windows::core::HRESULT(-2147467259));
        let error = failed(code::WRITER, "No se pudo", &other);
        assert_eq!(error.code, code::WRITER);
        assert!(error.message.starts_with("No se pudo: "));
        assert!(error.message.contains("0x80004005"));
    }
}
