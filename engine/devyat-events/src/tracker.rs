//! Which gesture a change of the clipboard belongs to, and the identity of its content.

use crate::{ClipboardOp, Description, InputEvent, InputEventKind};
use std::collections::VecDeque;

/// An app writes the clipboard shortly after the key: a change up to this late is that copy.
const COPY_WINDOW: i64 = 1_200_000;
/// Some apps write one copy in several steps, and Windows announces each of them.
const SAME_WRITE: i64 = 500_000;

#[derive(Debug, Default)]
pub(crate) struct ClipboardTracker {
    /// Copies and cuts whose change has not arrived.
    gestures: VecDeque<(ClipboardOp, i64)>,
    current: Option<Clip>,
    clips: i64,
}

#[derive(Debug)]
struct Clip {
    id: i64,
    fingerprint: u64,
    /// When its last change arrived.
    changed: i64,
}

impl ClipboardTracker {
    pub(crate) fn gesture(&mut self, op: ClipboardOp, t: i64) {
        self.gestures.push_back((op, t));
    }

    pub(crate) fn forget_gestures(&mut self) {
        self.gestures.clear();
    }

    /// The clipboard changed at `t`. With a copy or cut waiting, the line carries the time of its key; without
    /// one it is an approximate `change`. `None` when it is one more step of the copy already written.
    pub(crate) fn changed(&mut self, t: i64, description: Description) -> Option<InputEvent> {
        self.gestures.retain(|(_, at)| t - at <= COPY_WINDOW);
        let gesture = self.gestures.pop_front();
        let repeated = self.current.as_ref().is_some_and(|clip| {
            clip.fingerprint == description.fingerprint && t - clip.changed <= SAME_WRITE
        });
        if repeated && gesture.is_none() {
            return None;
        }
        let event = match gesture {
            Some((op, at)) => self.record(op.as_str(), at, description),
            None => {
                let mut event = self.record("change", t, description);
                event.approx = Some(true);
                event
            }
        };
        if let Some(clip) = &mut self.current {
            clip.changed = t;
        }
        Some(event)
    }

    /// What was in the clipboard when the paste's key went down.
    pub(crate) fn pasted(&mut self, t: i64, description: Description) -> InputEvent {
        self.record(ClipboardOp::Paste.as_str(), t, description)
    }

    fn record(&mut self, op: &str, t: i64, description: Description) -> InputEvent {
        let id = match &self.current {
            Some(clip) if clip.fingerprint == description.fingerprint => clip.id,
            _ => {
                self.clips += 1;
                self.current = Some(Clip {
                    id: self.clips,
                    fingerprint: description.fingerprint,
                    changed: t,
                });
                self.clips
            }
        };
        let mut event = InputEvent::new(t, InputEventKind::Clipboard);
        event.op = Some(op.to_owned());
        event.clip = Some(id);
        event.kinds = Some(description.kinds);
        event.files = description.files;
        event.file_count = description.file_count;
        event.text_chars = description.text_chars;
        event.text_lines = description.text_lines;
        event.preview = description.preview;
        event.redacted = description.redacted;
        event
    }
}
