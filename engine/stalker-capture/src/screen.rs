//! One Windows.Graphics.Capture for one source.
//!
//! Windows calls back on a thread of its own with each new picture. The callback only puts it in a slot and
//! returns; the capture's thread keeps the frame rate, watches that the source is still there and hands
//! everything to a [`ScreenSink`]. Like ScreenCaptureKit, it delivers only when something changes on screen.

use crate::clock::{self, TICKS_PER_SECOND};
use crate::com::{self, failed};
use crate::d3d::Device;
use crate::geometry::PixelRect;
use crate::pace::Pacer;
use crate::sources::{CaptureItem, CaptureTarget};
use crate::{Error, Result, code, desktop, displays};
use stalker_session::RecordingPreset;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess,
    GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{HSTRING, IInspectable, Interface};

/// Pictures Windows can have out at once: one in the slot, those a [`crate::video::ScreenWriter`] queues or
/// draws, and one free for the next change.
const BUFFERS: i32 = 6;
const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
/// How often a window's place on screen is looked up, and how often a display is checked to be connected.
const WINDOW_WATCH: i64 = TICKS_PER_SECOND / 10;
const DISPLAY_WATCH: i64 = TICKS_PER_SECOND;

/// A captured picture, still in the graphics card. Dropping it gives its texture back to Windows, so it must not
/// be kept: a capture whose pictures are all taken delivers nothing.
pub struct CapturedFrame {
    frame: Option<Direct3D11CaptureFrame>,
    texture: ID3D11Texture2D,
    ticks: i64,
    width: i32,
    height: i32,
}

impl CapturedFrame {
    /// A picture from elsewhere than a [`ScreenCapture`]: BGRA, on the same [`Device`] as its reader, and not
    /// written again while this lives.
    pub fn from_texture(texture: ID3D11Texture2D, ticks: i64) -> Self {
        let size = crate::convert::describe(&texture);
        Self {
            frame: None,
            texture,
            ticks,
            width: size.Width as i32,
            height: size.Height as i32,
        }
    }

    /// [`Self::from_texture`] with a picture that covers only the top left of its texture.
    pub(crate) fn from_part(
        texture: ID3D11Texture2D,
        ticks: i64,
        (width, height): (i32, i32),
    ) -> Self {
        Self {
            frame: None,
            texture,
            ticks,
            width,
            height,
        }
    }

    fn new(frame: Direct3D11CaptureFrame) -> windows::core::Result<Self> {
        let size = frame.ContentSize()?;
        let ticks = clock::from_system_relative(frame.SystemRelativeTime()?);
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: a live surface of Direct3D 11, whose texture is a 2D one.
        let texture = unsafe { access.GetInterface()? };
        Ok(Self {
            frame: Some(frame),
            texture,
            ticks,
            width: size.Width,
            height: size.Height,
        })
    }

    /// The texture. It can be larger than the picture, which starts at its top left.
    pub fn texture(&self) -> &ID3D11Texture2D {
        &self.texture
    }

    /// When the picture was composed, in the ticks of [`clock`].
    pub fn ticks(&self) -> i64 {
        self.ticks
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }
}

impl Drop for CapturedFrame {
    fn drop(&mut self) {
        if let Some(frame) = &self.frame {
            // A frame of a closed pool is already closed.
            let _ = frame.Close();
        }
    }
}

/// What a capture delivers, always from its own thread. Every call must return quickly.
pub trait ScreenSink: Send + Sync + 'static {
    fn frame(&self, frame: CapturedFrame);

    /// The recorded window is now somewhere else, in pixels of the desktop. The input log needs it.
    fn moved(&self, _bounds: PixelRect) {}

    /// The source is gone and nothing more will come. The capture still has to be dropped.
    fn ended(&self, error: Error);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenOptions {
    pub frames_per_second: i64,
    pub shows_cursor: bool,
}

impl From<&RecordingPreset> for ScreenOptions {
    fn from(preset: &RecordingPreset) -> Self {
        Self {
            frames_per_second: preset.frames_per_second,
            shows_cursor: preset.shows_cursor,
        }
    }
}

/// A running capture. Dropping it stops it: no call to its sink is in progress or comes after.
pub struct ScreenCapture {
    shared: Arc<Shared>,
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    arrived: Option<i64>,
    closed: Option<i64>,
    thread: Option<JoinHandle<()>>,
}

struct Shared {
    device: Device,
    slot: Mutex<Slot>,
    wake: Condvar,
    /// Size of the pool's textures.
    size: Mutex<SizeInt32>,
}

#[derive(Default)]
struct Slot {
    latest: Option<CapturedFrame>,
    closed: bool,
    stopped: bool,
}

impl ScreenCapture {
    pub fn start(
        device: &Device,
        target: &CaptureTarget,
        options: ScreenOptions,
        sink: Arc<dyn ScreenSink>,
    ) -> Result<Self> {
        com::join_apartment()?;
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return Err(Error::new(
                code::CAPTURE,
                "Este Windows no permite capturar la pantalla.",
            ));
        }
        let wrong = |error: windows::core::Error| {
            failed(
                code::CAPTURE,
                "No se pudo iniciar la captura de pantalla",
                &error,
            )
        };
        let mut capture = Self::open(device, target, options).map_err(wrong)?;
        let shared = Arc::clone(&capture.shared);
        let (item, bounds) = (target.item, target.bounds);
        capture.thread = Some(
            std::thread::Builder::new()
                .name("stalker-screen".to_owned())
                .spawn(move || shared.deliver(item, bounds, options.frames_per_second, &*sink))
                .map_err(|error| {
                    Error::new(
                        code::CAPTURE,
                        format!("No se pudo iniciar la captura de pantalla: {error}."),
                    )
                })?,
        );
        // From here a failure drops `capture`, which undoes the rest.
        capture.session.StartCapture().map_err(wrong)?;
        Ok(capture)
    }

    fn open(
        device: &Device,
        target: &CaptureTarget,
        options: ScreenOptions,
    ) -> windows::core::Result<Self> {
        let item = capture_item(target.item)?;
        let size = usable(item.Size()?);
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device.winrt()?,
            FORMAT,
            BUFFERS,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        configure(&session, options)?;
        let mut capture = Self {
            shared: Arc::new(Shared {
                device: device.clone(),
                slot: Mutex::default(),
                wake: Condvar::new(),
                size: Mutex::new(size),
            }),
            item,
            pool,
            session,
            arrived: None,
            closed: None,
            thread: None,
        };
        let shared = Arc::clone(&capture.shared);
        let arrived =
            TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |pool, _| {
                if let Some(pool) = pool.as_ref() {
                    shared.arrived(pool);
                }
                Ok(())
            });
        capture.arrived = Some(capture.pool.FrameArrived(&arrived)?);
        let shared = Arc::clone(&capture.shared);
        let closed = TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
            shared.lock().closed = true;
            shared.wake.notify_all();
            Ok(())
        });
        capture.closed = Some(capture.item.Closed(&closed)?);
        Ok(capture)
    }

    /// The same as dropping it.
    pub fn stop(self) {}
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        // Each of these fails only when Windows already closed it.
        if let Some(token) = self.arrived.take() {
            let _ = self.pool.RemoveFrameArrived(token);
        }
        if let Some(token) = self.closed.take() {
            let _ = self.item.RemoveClosed(token);
        }
        let _ = self.session.Close();
        let _ = self.pool.Close();
        let last = {
            let mut slot = self.shared.lock();
            slot.stopped = true;
            slot.latest.take()
        };
        drop(last);
        self.shared.wake.notify_all();
        // A sink that drops its capture from inside a call cannot wait for itself.
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs on a thread of Windows. A picture that nobody took yet is replaced: the newest is the good one.
    fn arrived(&self, pool: &Direct3D11CaptureFramePool) {
        let Ok(frame) = pool.TryGetNextFrame().and_then(CapturedFrame::new) else {
            return;
        };
        let content = SizeInt32 {
            Width: frame.width,
            Height: frame.height,
        };
        // A minimized window has no picture.
        if content.Width <= 0 || content.Height <= 0 {
            return;
        }
        let previous = {
            let mut slot = self.lock();
            if slot.stopped {
                return;
            }
            slot.latest.replace(frame)
        };
        drop(previous);
        self.wake.notify_all();
        self.follow(pool, content);
    }

    /// Makes the pool's textures the size of the content, after the window or the display changed. The next
    /// picture comes whole; the current one, if it grew, was cut by Windows to the old size.
    fn follow(&self, pool: &Direct3D11CaptureFramePool, content: SizeInt32) {
        {
            let mut size = self.size.lock().unwrap_or_else(PoisonError::into_inner);
            if *size == content {
                return;
            }
            *size = content;
        }
        if let Ok(device) = self.device.winrt() {
            // It fails only with the device lost or the capture closing, and the thread reports the first.
            let _ = pool.Recreate(&device, FORMAT, BUFFERS, content);
        }
    }

    /// The body of the capture's thread.
    fn deliver(
        &self,
        item: CaptureItem,
        mut bounds: PixelRect,
        frames_per_second: i64,
        sink: &dyn ScreenSink,
    ) {
        let watch = match item {
            CaptureItem::Window(_) => WINDOW_WATCH,
            CaptureItem::Display(_) => DISPLAY_WATCH,
        };
        let mut pacer = Pacer::new(frames_per_second);
        let mut next_watch = clock::now();
        let mut slot = self.lock();
        while !slot.stopped {
            if slot.closed {
                drop(slot);
                return sink.ended(self.device.lost().unwrap_or_else(|| gone(item)));
            }
            let now = clock::now();
            if now >= next_watch {
                drop(slot);
                if let Some(error) = self.device.lost() {
                    return sink.ended(error);
                }
                match whereabouts(item) {
                    Whereabouts::Gone => return sink.ended(gone(item)),
                    Whereabouts::Hidden => {}
                    Whereabouts::At(place) => {
                        if place != bounds {
                            bounds = place;
                            sink.moved(place);
                        }
                    }
                }
                next_watch = clock::now() + watch;
                slot = self.lock();
                continue;
            }
            let ready = slot
                .latest
                .as_ref()
                .is_some_and(|frame| pacer.is_due(frame.ticks) || now >= pacer.flush_at());
            if ready && let Some(frame) = slot.latest.take() {
                pacer.accept(frame.ticks);
                drop(slot);
                sink.frame(frame);
                slot = self.lock();
                continue;
            }
            let until = if slot.latest.is_some() {
                next_watch.min(pacer.flush_at())
            } else {
                next_watch
            };
            let wait = Duration::from_nanos((until - now).max(1) as u64 * 100);
            slot = self
                .wake
                .wait_timeout(slot, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

enum Whereabouts {
    At(PixelRect),
    /// Still there, with no place of its own: a minimized window.
    Hidden,
    Gone,
}

fn whereabouts(item: CaptureItem) -> Whereabouts {
    match item {
        CaptureItem::Display(handle) => {
            displays::bounds(handle).map_or(Whereabouts::Gone, Whereabouts::At)
        }
        CaptureItem::Window(handle) if !desktop::is_open(handle) => Whereabouts::Gone,
        CaptureItem::Window(handle) => {
            desktop::shown_bounds(handle).map_or(Whereabouts::Hidden, Whereabouts::At)
        }
    }
}

fn gone(item: CaptureItem) -> Error {
    let message = match item {
        CaptureItem::Window(_) => "La ventana que se grababa se cerró.",
        CaptureItem::Display(_) => "La pantalla que se grababa se desconectó.",
    };
    Error::new(code::SOURCE_CLOSED, message)
}

fn capture_item(item: CaptureItem) -> windows::core::Result<GraphicsCaptureItem> {
    let factory: IGraphicsCaptureItemInterop =
        windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    // SAFETY: a live factory. A handle that is no longer valid makes the call fail.
    unsafe {
        match item {
            CaptureItem::Display(handle) => factory.CreateForMonitor(HMONITOR(handle as *mut _)),
            CaptureItem::Window(handle) => factory.CreateForWindow(HWND(handle as *mut _)),
        }
    }
}

/// A window that is being opened can still measure nothing, and the pool does not take that.
fn usable(size: SizeInt32) -> SizeInt32 {
    SizeInt32 {
        Width: size.Width.max(1),
        Height: size.Height.max(1),
    }
}

fn configure(
    session: &GraphicsCaptureSession,
    options: ScreenOptions,
) -> windows::core::Result<()> {
    if has_setting("IsCursorCaptureEnabled") {
        session.SetIsCursorCaptureEnabled(options.shows_cursor)?;
    }
    if has_setting("IsBorderRequired") {
        ask_for_no_border();
        // Without permission the yellow border stays, and the recording is still good.
        let _ = session.SetIsBorderRequired(false);
    }
    // Windows 11 24H2. A little under the interval, since it also has to let refreshes jitter; before that, the
    // capture's thread does all the work.
    if has_setting("MinUpdateInterval") {
        let interval = TICKS_PER_SECOND / options.frames_per_second.max(1) * 3 / 4;
        let _ = session.SetMinUpdateInterval(TimeSpan { Duration: interval });
    }
    Ok(())
}

fn has_setting(name: &str) -> bool {
    ApiInformation::IsPropertyPresent(
        &HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession"),
        &HSTRING::from(name),
    )
    .unwrap_or(false)
}

/// Asks Windows, once per process, to capture without the yellow border. True when it allowed it.
///
/// A packaged app may show a dialog the first time, so whoever records calls this before fixing the epoch; the
/// answer is awaited for ten seconds at most.
pub fn ask_for_no_border() -> bool {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    *ALLOWED.get_or_init(|| {
        com::join_apartment().is_ok()
            && has_setting("IsBorderRequired")
            && borderless_access().unwrap_or(false)
    })
}

fn borderless_access() -> windows::core::Result<bool> {
    let request = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    // 0 is `AsyncStatus::Started`, a type that `windows` does not export.
    while request.Status()?.0 == 0 {
        if Instant::now() >= deadline {
            request.Cancel()?;
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(request.GetResults()? == AppCapabilityAccessStatus::Allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_without_size_still_gets_a_pool() {
        let size = usable(SizeInt32 {
            Width: 0,
            Height: 40,
        });
        assert_eq!((size.Width, size.Height), (1, 40));
    }

    #[test]
    fn each_source_says_how_it_ended() {
        let window = gone(CaptureItem::Window(1));
        assert_eq!(window.code, code::SOURCE_CLOSED);
        assert!(window.message.contains("ventana"));
        assert!(gone(CaptureItem::Display(1)).message.contains("pantalla"));
    }
}
