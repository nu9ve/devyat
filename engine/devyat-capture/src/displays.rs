//! The connected displays, as Windows lists them. [`crate::sources`] turns them into sources.

use crate::com;
use crate::geometry::PixelRect;
use std::marker::PhantomData;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor,
    MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::BOOL;

/// Makes the whole process see physical pixels. Call it first thing in `main`; the functions of this crate do
/// not depend on it, but the input hooks of the process do.
pub fn use_physical_pixels() {
    // SAFETY: takes a constant. It fails when a manifest already set it, which is as good.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// While it lives, Windows gives this thread physical pixels, whatever the process declared.
pub(crate) struct PhysicalPixels {
    previous: DPI_AWARENESS_CONTEXT,
    /// It belongs to the thread that made it.
    _thread: PhantomData<*const ()>,
}

impl PhysicalPixels {
    pub fn new() -> Self {
        Self {
            // SAFETY: takes a constant and changes only this thread.
            previous: unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            },
            _thread: PhantomData,
        }
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        if !self.previous.0.is_null() {
            // SAFETY: the value that Windows gave for this same thread.
            let _ = unsafe { SetThreadDpiAwarenessContext(self.previous) };
        }
    }
}

/// A display as Windows knows it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Monitor {
    pub handle: isize,
    /// The path of the monitor's device: the same across restarts and cables unplugged and plugged back in the
    /// same port. Without one, the name of its output (`\\.\DISPLAY1`).
    pub id: String,
    /// The name the monitor says it has. Empty for many laptop panels.
    pub name: String,
    pub bounds: PixelRect,
    pub scale: f64,
    pub is_primary: bool,
}

/// The displays connected now, the main one first and the rest from left to right.
pub(crate) fn connected() -> Vec<Monitor> {
    let _pixels = PhysicalPixels::new();
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: `collect` runs only during this call, while `handles` is alive and nobody else uses it.
    let _ = unsafe {
        EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize))
    };
    let names = device_names();
    let mut monitors: Vec<Monitor> = handles
        .into_iter()
        .filter_map(|handle| describe(handle, &names))
        .collect();
    monitors.sort_by_key(|monitor| (!monitor.is_primary, monitor.bounds.x, monitor.bounds.y));
    monitors
}

/// Where a display is now, or `None` when it was disconnected.
pub(crate) fn bounds(handle: isize) -> Option<PixelRect> {
    let _pixels = PhysicalPixels::new();
    information(HMONITOR(handle as *mut _)).map(|info| info.monitorInfo.rcMonitor.into())
}

/// Physical pixels per point of a display.
pub(crate) fn scale(handle: HMONITOR) -> f64 {
    let (mut horizontal, mut vertical) = (0, 0);
    // SAFETY: the outputs outlive the call.
    let result =
        unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut horizontal, &mut vertical) };
    if result.is_ok() && horizontal > 0 {
        f64::from(horizontal) / 96.0
    } else {
        1.0
    }
}

unsafe extern "system" fn collect(
    handle: HMONITOR,
    _context: HDC,
    _bounds: *mut RECT,
    handles: LPARAM,
) -> BOOL {
    // SAFETY: `connected` passes a pointer to its own vector, alive during the enumeration.
    unsafe { (*(handles.0 as *mut Vec<HMONITOR>)).push(handle) };
    true.into()
}

fn information(handle: HMONITOR) -> Option<MONITORINFOEXW> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `cbSize` says that the output is the extended structure, whose first field is the basic one; the
    // pointer covers it whole.
    unsafe { GetMonitorInfoW(handle, (&raw mut info).cast::<MONITORINFO>()) }
        .as_bool()
        .then_some(info)
}

fn describe(handle: HMONITOR, names: &[DeviceName]) -> Option<Monitor> {
    let info = information(handle)?;
    let output = com::text(&info.szDevice);
    let device = names.iter().find(|name| name.output == output);
    Some(Monitor {
        handle: handle.0 as isize,
        id: device
            .map(|device| device.path.clone())
            .filter(|path| !path.is_empty())
            .unwrap_or(output),
        name: device.map_or_else(String::new, |device| device.name.clone()),
        bounds: info.monitorInfo.rcMonitor.into(),
        scale: scale(handle),
        is_primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

struct DeviceName {
    output: String,
    path: String,
    name: String,
}

/// The monitor behind each active output. Empty when Windows does not say, as in some remote sessions.
fn device_names() -> Vec<DeviceName> {
    active_paths().iter().filter_map(device_name).collect()
}

fn active_paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    // The configuration can change between both calls; it settles within a few tries.
    for _ in 0..4 {
        let (mut path_count, mut mode_count) = (0, 0);
        // SAFETY: the outputs outlive the call.
        let sizes = unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
        };
        if sizes != ERROR_SUCCESS {
            break;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        // SAFETY: each vector has the length its counter says, and they outlive the call.
        let result = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if result == ERROR_SUCCESS {
            paths.truncate(path_count as usize);
            return paths;
        }
        if result != ERROR_INSUFFICIENT_BUFFER {
            break;
        }
    }
    Vec::new()
}

fn device_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<DeviceName> {
    let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: each header is the first field of its structure and says its type and size; the pointers cover the
    // structures whole.
    let found = unsafe {
        DisplayConfigGetDeviceInfo((&raw mut source).cast()) == 0
            && DisplayConfigGetDeviceInfo((&raw mut target).cast()) == 0
    };
    found.then(|| DeviceName {
        output: com::text(&source.viewGdiDeviceName),
        path: com::text(&target.monitorDevicePath),
        name: com::text(&target.monitorFriendlyDeviceName)
            .trim()
            .to_owned(),
    })
}
