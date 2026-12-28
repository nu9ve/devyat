//! Colors for a pad: the closest of the nine a controller profile can draw, and what a state shows.

use super::LightState;
use nu9ve_midi::{Color, Rgb};

/// Below this every channel is black to the eye, and a pad shows nothing.
const BLACK: u8 = 12;

/// The closest named color of `#rrggbb`, by hue; white under a quarter of chroma. `None`: not a color, or black.
/// The rule of `MIDIColor.nearest` in the core's Swift, which its Rust does not have yet.
pub fn nearest(hex: &str) -> Option<Color> {
    const HUES: [(f64, Color); 9] = [
        (0.0, Color::Red),
        (30.0, Color::Orange),
        (60.0, Color::Yellow),
        (120.0, Color::Green),
        (180.0, Color::Cyan),
        (230.0, Color::Blue),
        (275.0, Color::Purple),
        (320.0, Color::Pink),
        (360.0, Color::Red),
    ];
    let Rgb(channels) = Rgb::parse(hex)?;
    if channels.iter().all(|channel| *channel <= BLACK) {
        return None;
    }
    let [r, g, b] = channels.map(|channel| f64::from(channel) / 255.0);
    let high = r.max(g).max(b);
    let chroma = high - r.min(g).min(b);
    if chroma / high < 0.25 {
        return Some(Color::White);
    }
    let sixth = if high == r {
        (g - b) / chroma
    } else if high == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    let hue = (sixth * 60.0).rem_euclid(360.0);
    HUES.into_iter()
        .min_by(|(a, _), (b, _)| (a - hue).abs().total_cmp(&(b - hue).abs()))
        .map(|(_, color)| color)
}

/// What a state shows: nothing when off; from its color or temperature, as the agent computes it; else what it
/// showed before.
pub(super) fn preview(state: &LightState, before: Option<&str>) -> Option<String> {
    if state.on == Some(false) {
        return None;
    }
    if state.xy.is_some() || state.mirek.is_some() {
        let shown = nu9ve_lights::state::preview(state);
        if shown.is_some() {
            return shown;
        }
    }
    before
        .map(str::to_owned)
        .or_else(|| (state.on == Some(true)).then(|| "#ffffff".to_owned()))
}
