//! Waiting for a change in a folder: the registry of the suite, where an agent appears.

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FindFirstChangeNotificationW(folder: *const u16, subtree: i32, filter: u32) -> Handle;
    fn FindNextChangeNotification(change: Handle) -> i32;
    fn FindCloseChangeNotification(change: Handle) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
}

const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x0000_0001;
const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x0000_0010;
const INVALID_HANDLE_VALUE: isize = -1;
const WAIT_OBJECT_0: u32 = 0;
const INFINITE: u32 = u32::MAX;

/// Windows keeps the changes from the moment it is made, so whoever looks at the folder after a wait misses none.
pub(super) struct Changes(Handle);

// SAFETY: a kernel handle can be used and closed from any thread.
unsafe impl Send for Changes {}

impl Changes {
    pub fn of(folder: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let folder: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
        // SAFETY: the path ends in 0 and outlives the call; the handle is owned by the value.
        let handle = unsafe { FindFirstChangeNotificationW(folder.as_ptr(), 0, filter) };
        if handle as isize == INVALID_HANDLE_VALUE || handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(handle))
    }

    /// Returns when something changed since the last time. `false` when it cannot be known any more.
    pub fn wait(&mut self) -> bool {
        // SAFETY: the handle is open while the value lives.
        unsafe {
            WaitForSingleObject(self.0, INFINITE) == WAIT_OBJECT_0
                && FindNextChangeNotification(self.0) != 0
        }
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        // SAFETY: an owned handle, closed once.
        unsafe { FindCloseChangeNotification(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_before_the_wait_is_not_lost() {
        let folder = tempfile::tempdir().unwrap();
        let mut changes = Changes::of(folder.path()).unwrap();
        std::fs::write(folder.path().join("suite.json"), "{}").unwrap();
        assert!(changes.wait());
    }
}
