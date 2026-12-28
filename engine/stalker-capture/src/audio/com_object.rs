//! The two COM objects that Windows calls back on, made by hand: `#[implement]` expands to paths of
//! `windows-core`, which this crate does not depend on.

use super::devices::DeviceChange;
use super::worker::Event;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering, fence};
use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Vtbl, IMMNotificationClient,
    IMMNotificationClient_Vtbl, eCapture, eConsole,
};
use windows::Win32::System::Com::IAgileObject;
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR};

/// An object with one interface. It is agile: Windows may call it from any thread, so `S` must allow it.
#[repr(C)]
struct Object<V: 'static, S> {
    /// First, since a COM pointer is a pointer to this field.
    vtable: &'static V,
    count: AtomicU32,
    interface: GUID,
    state: S,
}

impl<V: 'static, S: Send + Sync + 'static> Object<V, S> {
    const UNKNOWN: IUnknown_Vtbl = IUnknown_Vtbl {
        QueryInterface: Self::query,
        AddRef: Self::add_ref,
        Release: Self::release,
    };

    /// A new object with one reference, which belongs to the caller.
    fn create(vtable: &'static V, interface: GUID, state: S) -> *mut c_void {
        Box::into_raw(Box::new(Self {
            vtable,
            count: AtomicU32::new(1),
            interface,
            state,
        }))
        .cast()
    }

    /// # Safety
    /// `this` is a live object made by [`Self::create`].
    unsafe fn of<'a>(this: *mut c_void) -> &'a Self {
        // SAFETY: by this function's contract; the object is only read after it is made.
        unsafe { &*this.cast::<Self>() }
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
            let object = Self::of(this);
            let asked = *asked;
            if asked == IUnknown::IID || asked == IAgileObject::IID || asked == object.interface {
                object.count.fetch_add(1, Ordering::Relaxed);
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
        unsafe { Self::of(this) }
            .count
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: COM calls with a live object.
        let left = unsafe { Self::of(this) }
            .count
            .fetch_sub(1, Ordering::Release)
            - 1;
        if left == 0 {
            fence(Ordering::Acquire);
            // SAFETY: that was the last reference, and the object came from `Box::into_raw`.
            drop(unsafe { Box::from_raw(this.cast::<Self>()) });
        }
        left
    }
}

type Completion = Object<IActivateAudioInterfaceCompletionHandler_Vtbl, Arc<Event>>;

static COMPLETION: IActivateAudioInterfaceCompletionHandler_Vtbl =
    IActivateAudioInterfaceCompletionHandler_Vtbl {
        base__: Completion::UNKNOWN,
        ActivateCompleted: activated,
    };

/// Sets `done` when an activation ends, well or not.
pub(super) fn completion(done: Arc<Event>) -> IActivateAudioInterfaceCompletionHandler {
    let raw = Completion::create(
        &COMPLETION,
        IActivateAudioInterfaceCompletionHandler::IID,
        done,
    );
    // SAFETY: a new object with the table of this interface; the wrapper takes its only reference.
    unsafe { IActivateAudioInterfaceCompletionHandler::from_raw(raw) }
}

unsafe extern "system" fn activated(this: *mut c_void, _operation: *mut c_void) -> HRESULT {
    // SAFETY: only objects of `completion` have this table.
    unsafe { Completion::of(this) }.state.set();
    S_OK
}

pub(super) type OnChange = Box<dyn Fn(DeviceChange) + Send + Sync>;
type Notifier = Object<IMMNotificationClient_Vtbl, OnChange>;

static NOTIFIER: IMMNotificationClient_Vtbl = IMMNotificationClient_Vtbl {
    base__: Notifier::UNKNOWN,
    OnDeviceStateChanged: state_changed,
    OnDeviceAdded: ignored,
    OnDeviceRemoved: removed,
    OnDefaultDeviceChanged: default_changed,
    OnPropertyValueChanged: property_changed,
};

/// Calls `on_change` from a thread of Windows with each change of the devices.
pub(super) fn notifier(on_change: OnChange) -> IMMNotificationClient {
    let raw = Notifier::create(&NOTIFIER, IMMNotificationClient::IID, on_change);
    // SAFETY: a new object with the table of this interface; the wrapper takes its only reference.
    unsafe { IMMNotificationClient::from_raw(raw) }
}

/// # Safety
/// `this` is a live object of `notifier`.
unsafe fn tell(this: *mut c_void, change: DeviceChange) -> HRESULT {
    // SAFETY: by this function's contract.
    (unsafe { Notifier::of(this) }.state)(change);
    S_OK
}

/// # Safety
/// `id` is null or a string that Windows keeps alive during the call.
unsafe fn id_of(id: PCWSTR) -> Option<String> {
    // SAFETY: by this function's contract.
    (!id.is_null()).then(|| String::from_utf16_lossy(unsafe { id.as_wide() }))
}

unsafe extern "system" fn state_changed(
    this: *mut c_void,
    id: PCWSTR,
    state: DEVICE_STATE,
) -> HRESULT {
    // SAFETY: only objects of `notifier` have this table, and Windows gives a valid string.
    unsafe {
        let Some(id) = id_of(id) else { return S_OK };
        let change = if state == DEVICE_STATE_ACTIVE {
            DeviceChange::Connected(id)
        } else {
            DeviceChange::Disconnected(id)
        };
        tell(this, change)
    }
}

/// A new device is said to be active right after, by its state.
unsafe extern "system" fn ignored(_this: *mut c_void, _id: PCWSTR) -> HRESULT {
    S_OK
}

unsafe extern "system" fn removed(this: *mut c_void, id: PCWSTR) -> HRESULT {
    // SAFETY: as in `state_changed`.
    unsafe {
        match id_of(id) {
            Some(id) => tell(this, DeviceChange::Disconnected(id)),
            None => S_OK,
        }
    }
}

unsafe extern "system" fn default_changed(
    this: *mut c_void,
    flow: EDataFlow,
    role: ERole,
    id: PCWSTR,
) -> HRESULT {
    // Windows tells it once for each role; Stalker uses only this one.
    if role != eConsole {
        return S_OK;
    }
    // SAFETY: as in `state_changed`; without any device left the string is null.
    unsafe {
        let id = id_of(id);
        let change = if flow == eCapture {
            DeviceChange::DefaultInput(id)
        } else {
            DeviceChange::DefaultOutput(id)
        };
        tell(this, change)
    }
}

unsafe extern "system" fn property_changed(
    _this: *mut c_void,
    _id: PCWSTR,
    _key: PROPERTYKEY,
) -> HRESULT {
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use windows::Win32::Media::Audio::{
        DEVICE_STATE_UNPLUGGED, IAudioClient, eCommunications, eRender,
    };
    use windows::core::w;

    #[test]
    fn the_object_answers_only_to_its_interfaces() {
        let held = Arc::new(Event::new().unwrap());
        let handler = completion(Arc::clone(&held));
        assert_eq!(Arc::strong_count(&held), 2);
        let agile: IAgileObject = handler.cast().unwrap();
        assert!(handler.cast::<IAudioClient>().is_err());
        drop(handler);
        // The other reference keeps it alive.
        assert_eq!(Arc::strong_count(&held), 2);
        drop(agile);
        assert_eq!(Arc::strong_count(&held), 1);
    }

    #[test]
    fn each_change_is_told_once() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::clone(&told);
        let client = notifier(Box::new(move |change| list.lock().unwrap().push(change)));
        // SAFETY: a live object of this module and constant strings.
        unsafe {
            client.OnDeviceAdded(w!("uno")).unwrap();
            client
                .OnDeviceStateChanged(w!("uno"), DEVICE_STATE_ACTIVE)
                .unwrap();
            client
                .OnDeviceStateChanged(w!("uno"), DEVICE_STATE_UNPLUGGED)
                .unwrap();
            client
                .OnDefaultDeviceChanged(eCapture, eConsole, w!("dos"))
                .unwrap();
            client
                .OnDefaultDeviceChanged(eCapture, eCommunications, w!("dos"))
                .unwrap();
            client
                .OnDefaultDeviceChanged(eRender, eConsole, PCWSTR::null())
                .unwrap();
        }
        assert_eq!(
            *told.lock().unwrap(),
            [
                DeviceChange::Connected("uno".into()),
                DeviceChange::Disconnected("uno".into()),
                DeviceChange::DefaultInput(Some("dos".into())),
                DeviceChange::DefaultOutput(None),
            ]
        );
    }
}
