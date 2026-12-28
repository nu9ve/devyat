//! The COM object a source reader calls back on, made by hand: `#[implement]` expands to paths of `windows-core`,
//! which this crate does not depend on.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering, fence};
use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, S_OK};
use windows::Win32::Media::MediaFoundation::{
    IMFSample, IMFSourceReaderCallback, IMFSourceReaderCallback_Vtbl,
};
use windows::Win32::System::Com::IAgileObject;
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

/// Hears a reader, from the threads of Media Foundation.
pub(super) trait Reading: Send + Sync + 'static {
    /// The answer to one request. Without a sample there was nothing yet, or `status` or `flags` say why.
    fn read(&self, status: HRESULT, flags: u32, sample: Option<&IMFSample>);

    /// Nothing that was asked for before comes anymore.
    fn flushed(&self);
}

/// It is agile: Windows calls it from any thread.
#[repr(C)]
struct Object {
    /// First, since a COM pointer is a pointer to this field.
    vtable: &'static IMFSourceReaderCallback_Vtbl,
    count: AtomicU32,
    reading: Arc<dyn Reading>,
}

static TABLE: IMFSourceReaderCallback_Vtbl = IMFSourceReaderCallback_Vtbl {
    base__: IUnknown_Vtbl {
        QueryInterface: query,
        AddRef: add_ref,
        Release: release,
    },
    OnReadSample: read_sample,
    OnFlush: flushed,
    OnEvent: event,
};

pub(super) fn callback(reading: Arc<dyn Reading>) -> IMFSourceReaderCallback {
    let object = Box::into_raw(Box::new(Object {
        vtable: &TABLE,
        count: AtomicU32::new(1),
        reading,
    }));
    // SAFETY: a new object with the table of this interface; the wrapper takes its only reference.
    unsafe { IMFSourceReaderCallback::from_raw(object.cast()) }
}

/// # Safety
/// `this` is a live object made by [`callback`].
unsafe fn object<'a>(this: *mut c_void) -> &'a Object {
    // SAFETY: by this function's contract; the object is only read after it is made.
    unsafe { &*this.cast::<Object>() }
}

unsafe extern "system" fn query(
    this: *mut c_void,
    asked: *const GUID,
    found: *mut *mut c_void,
) -> HRESULT {
    if asked.is_null() || found.is_null() {
        return E_POINTER;
    }
    // SAFETY: COM calls with a live object and valid pointers, checked just above.
    unsafe {
        let asked = *asked;
        let is_known = [
            IUnknown::IID,
            IAgileObject::IID,
            IMFSourceReaderCallback::IID,
        ]
        .contains(&asked);
        if is_known {
            object(this).count.fetch_add(1, Ordering::Relaxed);
            *found = this;
            S_OK
        } else {
            *found = null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: COM calls with a live object.
    unsafe { object(this) }
        .count
        .fetch_add(1, Ordering::Relaxed)
        + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: COM calls with a live object.
    let left = unsafe { object(this) }
        .count
        .fetch_sub(1, Ordering::Release)
        - 1;
    if left == 0 {
        fence(Ordering::Acquire);
        // SAFETY: that was the last reference, and the object came from `Box::into_raw`.
        drop(unsafe { Box::from_raw(this.cast::<Object>()) });
    }
    left
}

unsafe extern "system" fn read_sample(
    this: *mut c_void,
    status: HRESULT,
    _stream: u32,
    flags: u32,
    _time: i64,
    sample: *mut c_void,
) -> HRESULT {
    // SAFETY: Media Foundation calls with a live object, and a sample that lives through the call or null.
    unsafe {
        object(this)
            .reading
            .read(status, flags, IMFSample::from_raw_borrowed(&sample));
    }
    S_OK
}

unsafe extern "system" fn flushed(this: *mut c_void, _stream: u32) -> HRESULT {
    // SAFETY: Media Foundation calls with a live object.
    unsafe { object(this) }.reading.flushed();
    S_OK
}

unsafe extern "system" fn event(_this: *mut c_void, _stream: u32, _event: *mut c_void) -> HRESULT {
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock;
    use std::sync::Mutex;
    use windows::Win32::Media::MediaFoundation::{IMFSourceReader, MF_E_SHUTDOWN};

    #[derive(Default)]
    struct Heard(Mutex<Vec<String>>);

    impl Reading for Heard {
        fn read(&self, status: HRESULT, flags: u32, sample: Option<&IMFSample>) {
            let line = format!("{} {flags} {}", status == MF_E_SHUTDOWN, sample.is_some());
            lock(&self.0).push(line);
        }

        fn flushed(&self) {
            lock(&self.0).push("flushed".to_owned());
        }
    }

    #[test]
    fn it_answers_to_its_interfaces_and_goes_with_the_last_reference() {
        let heard = Arc::new(Heard::default());
        let reading: Arc<dyn Reading> = Arc::clone(&heard) as _;
        let made = callback(reading);
        assert_eq!(Arc::strong_count(&heard), 2);
        let agile: IAgileObject = made.cast().unwrap();
        assert!(made.cast::<IMFSourceReader>().is_err());
        // SAFETY: a live object of this module; no sample is allowed.
        unsafe {
            made.OnReadSample(MF_E_SHUTDOWN, 0, 3, 0, None).unwrap();
            made.OnFlush(0).unwrap();
        }
        drop(made);
        assert_eq!(Arc::strong_count(&heard), 2);
        drop(agile);
        assert_eq!(Arc::strong_count(&heard), 1);
        assert_eq!(*lock(&heard.0), ["true 3 false", "flushed"]);
    }
}
