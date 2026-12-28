//! The civil time of the session: its offset, its zone and the wall clock of the epoch. None of it is used to
//! synchronize.

use stalker_session::Timestamp;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{s, w};

/// Seconds from 1601, where Windows starts to count, to 1970.
const WINDOWS_TO_UNIX: i64 = 11_644_473_600;
const FILE_TICKS: i64 = 10_000_000;

// Declared here because the crate does not enable the time module of `windows` for three functions.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn FileTimeToSystemTime(file: *const FILETIME, system: *mut SYSTEMTIME) -> i32;
    fn SystemTimeToTzSpecificLocalTime(
        zone: *const core::ffi::c_void,
        utc: *const SYSTEMTIME,
        local: *mut SYSTEMTIME,
    ) -> i32;
    fn SystemTimeToFileTime(system: *const SYSTEMTIME, file: *mut FILETIME) -> i32;
}

/// The local offset at an instant, in seconds, with the summer time it had then. 0 when Windows does not say.
pub(crate) fn utc_offset(at: Timestamp) -> i32 {
    offset(at.unix()).unwrap_or(0)
}

fn offset(unix: i64) -> Option<i32> {
    let ticks = u64::try_from((unix + WINDOWS_TO_UNIX) * FILE_TICKS).ok()?;
    let utc = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut fields, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut shifted = FILETIME::default();
    // SAFETY: every input and output outlives its call; without a zone it uses that of the system.
    let is_known = unsafe {
        FileTimeToSystemTime(&utc, &mut fields) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &fields, &mut local) != 0
            && SystemTimeToFileTime(&local, &mut shifted) != 0
    };
    let shifted = (u64::from(shifted.dwHighDateTime) << 32) | u64::from(shifted.dwLowDateTime);
    let seconds = (i64::try_from(shifted).ok()? - i64::try_from(ticks).ok()?) / FILE_TICKS;
    is_known.then_some(i32::try_from(seconds).ok()?)
}

/// The IANA name of the zone, such as `America/Hermosillo`, from the ICU that comes with Windows.
pub(crate) fn zone() -> Option<String> {
    type DefaultZone = unsafe extern "C" fn(*mut u16, i32, *mut i32) -> i32;
    // SAFETY: a library of the system, which stays loaded, and a function of it with the signature of
    // `ucal_getDefaultTimeZone`. It writes up to the capacity it is given.
    unsafe {
        let library = LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let function = GetProcAddress(library, s!("ucal_getDefaultTimeZone"))?;
        let default_zone =
            std::mem::transmute::<unsafe extern "system" fn() -> isize, DefaultZone>(function);
        let mut name = [0u16; 128];
        let mut status = 0;
        let length = default_zone(name.as_mut_ptr(), name.len() as i32, &mut status);
        // Positive is an error; negative, a warning.
        let length = usize::try_from(length).ok().filter(|_| status <= 0)?;
        String::from_utf16(name.get(..length)?)
            .ok()
            .filter(|name| name.contains('/') || name == "UTC")
    }
}

/// The wall clock now, in RFC 3339 with milliseconds.
pub(crate) fn wall_clock() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    with_milliseconds(since)
}

fn with_milliseconds(since: Duration) -> String {
    let seconds = i64::try_from(since.as_secs()).unwrap_or(0);
    let whole = Timestamp::from_unix(seconds).unwrap_or_else(Timestamp::now);
    let whole = whole.to_string();
    format!(
        "{}.{:03}Z",
        whole.trim_end_matches('Z'),
        since.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wall_clock_has_milliseconds() {
        assert_eq!(
            with_milliseconds(Duration::from_millis(1_766_592_000_045)),
            "2025-12-24T16:00:00.045Z"
        );
    }

    #[test]
    fn the_offset_is_one_that_exists() {
        for at in [
            Timestamp::now(),
            Timestamp::from_unix(1_750_000_000).unwrap(),
        ] {
            let seconds = utc_offset(at);
            assert!((-12 * 3_600..=14 * 3_600).contains(&seconds));
            assert_eq!(seconds % 900, 0);
        }
    }

    #[test]
    fn the_zone_has_the_name_of_a_place() {
        // An old Windows has no ICU, and then the manifest goes without it.
        if let Some(zone) = zone() {
            assert!(zone.contains('/') || zone == "UTC", "{zone}");
        }
    }
}
