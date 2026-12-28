//! When to say that no sound arrives.

use crate::clock::TICKS_PER_SECOND;
use stalker_session::TrackKind;

/// Says once that a track stopped receiving, and again only after it came back.
#[derive(Debug)]
pub(super) struct SilenceWatch {
    kind: TrackKind,
    is_told: bool,
}

impl SilenceWatch {
    /// A microphone always delivers, also in a quiet room.
    const MICROPHONE: i64 = 8 * TICKS_PER_SECOND;
    /// The computer delivers nothing while nothing plays, so this counts only when its source failed.
    const SYSTEM: i64 = 3 * TICKS_PER_SECOND;

    pub fn new(kind: TrackKind) -> Self {
        Self {
            kind,
            is_told: false,
        }
    }

    /// `last` is when the last buffer ended, or the epoch before the first one. `lost` is since when the capture
    /// has no device.
    pub fn check(&mut self, now: i64, last: i64, lost: Option<i64>) -> Option<&'static str> {
        let is_late = if self.kind == TrackKind::Microphone {
            now - last > Self::MICROPHONE
        } else {
            lost.is_some_and(|lost| now - lost.max(last) > Self::SYSTEM)
        };
        if !is_late {
            self.is_told = false;
            return None;
        }
        if std::mem::replace(&mut self.is_told, true) {
            return None;
        }
        Some(if self.kind == TrackKind::Microphone {
            "El micrófono no entrega audio desde hace 8 s. La grabación de pantalla continúa."
        } else {
            "El audio de la computadora dejó de llegar (¿cambió la salida de audio?). La pantalla sigue grabando."
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = TICKS_PER_SECOND;

    #[test]
    fn a_microphone_is_missed_after_eight_seconds() {
        let mut watch = SilenceWatch::new(TrackKind::Microphone);
        assert_eq!(watch.check(8 * SECOND, 0, None), None);
        let message = watch.check(8 * SECOND + 1, 0, None).unwrap();
        assert!(message.contains("8 s"));
        assert_eq!(watch.check(20 * SECOND, 0, None), None);
        // It came back and was lost again.
        assert_eq!(watch.check(21 * SECOND, 20 * SECOND, None), None);
        assert!(watch.check(30 * SECOND, 20 * SECOND, Some(0)).is_some());
    }

    #[test]
    fn a_silent_computer_is_normal_and_a_lost_output_is_not() {
        let mut watch = SilenceWatch::new(TrackKind::SystemAudio);
        assert_eq!(watch.check(600 * SECOND, 0, None), None);
        let lost = Some(600 * SECOND);
        assert_eq!(watch.check(603 * SECOND, 0, lost), None);
        assert!(watch.check(604 * SECOND, 0, lost).is_some());
        assert_eq!(watch.check(605 * SECOND, 0, lost), None);
        assert_eq!(watch.check(606 * SECOND, 0, None), None);
    }
}
