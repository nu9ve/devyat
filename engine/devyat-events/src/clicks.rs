use crate::MouseButton;

/// Counts double and triple clicks, which a Windows low-level hook does not report. The person's limits come
/// from the system: `GetDoubleClickTime` and `SM_CXDOUBLECLK` × `SM_CYDOUBLECLK`.
#[derive(Clone, Debug)]
pub struct ClickCounter {
    interval: i64,
    width: f64,
    height: f64,
    last: Option<Press>,
}

#[derive(Clone, Debug)]
struct Press {
    button: MouseButton,
    t: i64,
    x: f64,
    y: f64,
    count: i64,
}

impl ClickCounter {
    /// `interval` in µs; `width` and `height` of the rectangle around a click where the next one must fall.
    pub fn new(interval: i64, width: f64, height: f64) -> Self {
        Self {
            interval,
            width,
            height,
            last: None,
        }
    }

    /// 1 for a single click, 2 for the second of a double one…
    pub fn press(&mut self, t: i64, button: MouseButton, x: f64, y: f64) -> i64 {
        let previous = self.last.as_ref().filter(|last| {
            last.button == button
                && t - last.t <= self.interval
                && (x - last.x).abs() * 2.0 <= self.width
                && (y - last.y).abs() * 2.0 <= self.height
        });
        let count = previous.map_or(1, |last| last.count + 1);
        self.last = Some(Press {
            button,
            t,
            x,
            y,
            count,
        });
        count
    }

    /// The count of the press this release ends.
    pub fn release(&self, button: MouseButton) -> i64 {
        self.last
            .as_ref()
            .filter(|last| last.button == button)
            .map_or(1, |last| last.count)
    }
}
