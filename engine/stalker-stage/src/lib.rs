//! What a scene looks like, live: its cameras and screens, the compositor that puts them together and the window that
//! is shared in a call (`docs/windows-engine-api.md` §5.5), after `SceneSources.swift`, `SceneCompositor.swift` and the
//! window of `SceneController.swift`.
//!
//! [`Stage`] is all of it. It owns one thread, which draws; the window has another, since dragging it blocks its
//! messages, and each open camera has one more. Nothing of this exists while nobody looks: with the window closed or
//! minimized and no previews, the only thing left is a wait for cameras to be connected.
//!
//! **Limits of Windows.** A capture of a display cannot leave out a window that has to be visible to other apps. So
//! the picture of a display has a dark patch where the scene window shows, instead of itself without end.
#![cfg(windows)]

mod background;
mod camera;
mod canvas;
mod compositor;
mod image;
mod own_window;
mod shape;
mod sources;
mod stage;
mod texture;
mod win;
mod window;

pub use camera::{CameraAccess, CameraInfo, access, cameras, chosen};
pub use image::Jpeg;
pub use shape::Placement;
pub use stage::{LEASE, Listener, Program, Stage, Status};
pub use stalker_capture::{Error, Result};

use std::sync::{Mutex, MutexGuard, PoisonError};

/// The `code` of the errors of this crate; a lost graphics card keeps the one of `stalker-capture`.
pub mod code {
    /// The scene, its window or its picture could not be made.
    pub const SCENE: &str = "scene";
}

/// A panic in another thread does not take the scene with it: what it left is still used.
fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
