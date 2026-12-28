//! What the hooks and watchers send to the worker, and the queue it goes through.

use super::privacy::Verdict;
use crate::geometry::PixelRect;
use stalker_events::{MouseButton, Snapshot};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::SyncSender;

/// Virtual keys of the modifiers, one per side, in the order of the bits of [`HeldKeys`].
pub(super) const MODIFIER_KEYS: [u16; 8] = [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];

/// The modifiers down, one bit per key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct HeldKeys(u8);

impl HeldKeys {
    pub fn read(is_down: impl Fn(u16) -> bool) -> Self {
        MODIFIER_KEYS
            .iter()
            .fold(Self::default(), |held, vk| held.with(*vk, is_down(*vk)))
    }

    /// The same with one key changed. Other keys than the modifiers change nothing.
    pub fn with(self, vk: u16, down: bool) -> Self {
        let bit = Self::bit(vk);
        Self(if down { self.0 | bit } else { self.0 & !bit })
    }

    pub fn has(self, vk: u16) -> bool {
        self.0 & Self::bit(vk) != 0
    }

    pub fn keys(self) -> impl Iterator<Item = u16> {
        MODIFIER_KEYS.into_iter().filter(move |vk| self.has(*vk))
    }

    fn bit(vk: u16) -> u8 {
        MODIFIER_KEYS
            .iter()
            .position(|key| *key == vk)
            .map_or(0, |index| 1 << index)
    }
}

/// A key as the hook got it.
#[derive(Clone, Copy, Debug)]
pub(super) struct RawKey {
    pub t: i64,
    pub vk: u16,
    /// For `VK_PACKET`, a unit of UTF-16.
    pub scan: u32,
    pub extended: bool,
    pub down: bool,
    /// What Windows says is held, before this event.
    pub held: HeldKeys,
}

/// Where a mouse event happened, in physical pixels.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Spot {
    pub x: i32,
    pub y: i32,
    /// The process of the window under it, or 0 when it was not looked up.
    pub process: u32,
}

/// Times are µs since the session epoch.
#[derive(Debug)]
pub(super) enum Signal {
    Key(RawKey),
    Button {
        t: i64,
        button: MouseButton,
        down: bool,
        held: HeldKeys,
        at: Spot,
    },
    Move {
        t: i64,
        dragging: bool,
        at: Spot,
    },
    Wheel {
        t: i64,
        delta: i32,
        horizontal: bool,
        at: Spot,
    },
    /// A window came to the front.
    Foreground {
        t: i64,
        window: isize,
    },
    /// The focus went to another control. Which one is asked elsewhere.
    FocusChanged {
        t: i64,
    },
    /// Windows changed to or from the desktop of UAC, the lock screen or Ctrl+Alt+Del.
    DesktopSwitched {
        t: i64,
    },
    /// The hooks were installed again. `lost` when Windows had dropped them.
    HooksRestored {
        t: i64,
        lost: bool,
    },
    /// The focus as it was at `asked` or a moment later.
    FocusChecked {
        asked: i64,
        verdict: Verdict,
    },
    ClipboardChanged {
        t: i64,
    },
    /// The answer to a request. `None` when the clipboard could not be read.
    ClipboardRead {
        t: i64,
        paste: bool,
        snapshot: Option<Snapshot>,
    },
    ScreenMoved {
        t: i64,
        track: String,
        bounds: PixelRect,
    },
    /// Nothing after `t` belongs to the session.
    Stop {
        t: i64,
    },
}

/// The writing end of the queue. It never waits: a hook that waits is a hook that Windows removes.
#[derive(Clone)]
pub(super) struct Outbox {
    pub sender: SyncSender<Signal>,
    /// The queue was full and something did not fit.
    pub overflowed: Arc<AtomicBool>,
}

impl Outbox {
    pub fn send(&self, signal: Signal) {
        // A queue whose worker ended does not matter any more.
        if let Err(std::sync::mpsc::TrySendError::Full(_)) = self.sender.try_send(signal) {
            self.overflowed.store(true, Ordering::Relaxed);
        }
    }
}

/// When the hooks last saw something, in the milliseconds of `GetTickCount`.
#[derive(Debug, Default)]
pub(super) struct Seen(AtomicU32);

impl Seen {
    pub fn mark(&self, time: u32) {
        self.0.store(time, Ordering::Relaxed);
    }

    pub fn time(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_keys_keep_both_sides_apart() {
        let held = HeldKeys::read(|vk| vk == 0xA2 || vk == 0x5C);
        assert_eq!(held.keys().collect::<Vec<_>>(), [0xA2, 0x5C]);
        assert!(held.with(0xA3, true).with(0xA2, false).has(0xA3));
        assert!(!held.with(0xA2, false).has(0xA2));
        assert_eq!(held.with(0x41, true), held);
    }

    #[test]
    fn a_full_queue_is_noted_and_does_not_wait() {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let outbox = Outbox {
            sender,
            overflowed: Arc::default(),
        };
        outbox.send(Signal::FocusChanged { t: 1 });
        assert!(!outbox.overflowed.load(Ordering::Relaxed));
        outbox.send(Signal::FocusChanged { t: 2 });
        assert!(outbox.overflowed.load(Ordering::Relaxed));
        drop(receiver);
        outbox.send(Signal::FocusChanged { t: 3 });
    }
}
