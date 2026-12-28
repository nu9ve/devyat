//! From the raw log to `highlights.json`, in one pass.

use crate::{
    AppRange, ClickBurst, ClipboardItem, ClipboardPaste, Gap, InputEvent, InputEventKind,
    InputHighlights, KeySequence, ModifiedClick, Modifiers, Platform, Shortcut, TypingRun,
    clipboard_op, combo, is_command_like, is_navigation, log, special_key, symbol, text,
};
use nu9ve_fs::SyncMode;
use stalker_session::{Error, MediaTime, Result, json};
use std::path::Path;

/// Thresholds, in µs and in the unit of `pt`, and the system whose codes and shortcuts the log has.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub platform: Platform,
    pub typing_pause: i64,
    pub sequence_pause: i64,
    pub burst_interval: i64,
    pub burst_radius: f64,
    pub burst_minimum: i64,
    pub copy_repeat_window: i64,
}

impl Rules {
    pub fn new(platform: Platform) -> Self {
        Self {
            platform,
            typing_pause: 1_200_000,
            sequence_pause: 800_000,
            burst_interval: 350_000,
            burst_radius: 24.0,
            burst_minimum: 3,
            copy_repeat_window: 3_000_000,
        }
    }
}

/// What [`write_highlights`] read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Derived {
    pub events: usize,
    pub skipped_lines: usize,
}

/// Derives `output` from a session's `events.ndjson`, with the rules of the system that wrote it. The last app
/// in front ends at `duration`.
pub fn write_highlights(
    events: &Path,
    output: &Path,
    duration: Option<MediaTime>,
) -> Result<Derived> {
    let contents = log::read(events)?;
    let end = duration
        .filter(|time| time.is_valid())
        .map(|time| (time.seconds() * 1_000_000.0).round() as i64);
    let rules = Rules::new(contents.header.platform());
    let highlights = derive(&contents.events, end, &rules);
    let bytes = json::pretty(&serde_json::to_value(&highlights).map_err(log::unwritable)?);
    nu9ve_fs::atomic_write_with(output, &bytes, SyncMode::Plain).map_err(|error| {
        Error::new(
            stalker_session::code::STORAGE,
            format!("No se pudo escribir highlights.json: {error}."),
        )
    })?;
    Ok(Derived {
        events: contents.events.len(),
        skipped_lines: contents.skipped_lines,
    })
}

/// `events` in order of `t`; `end` is the session's duration in µs.
pub fn derive(events: &[InputEvent], end: Option<i64>, rules: &Rules) -> InputHighlights {
    let mut deriver = Deriver {
        rules,
        out: InputHighlights::default(),
        app: None,
        typing: None,
        sequence: None,
        burst: None,
    };
    for event in events {
        deriver.add(event);
    }
    let last = events.last().map_or(0, |event| event.t);
    deriver.close_runs();
    deriver.close_app(end.unwrap_or(0).max(last));
    deriver.out
}

struct Deriver<'a> {
    rules: &'a Rules,
    out: InputHighlights,
    app: Option<Front>,
    typing: Option<TypingRun>,
    sequence: Option<KeySequence>,
    burst: Option<Burst<'a>>,
}

struct Front {
    bundle: String,
    name: Option<String>,
    start: i64,
}

struct Burst<'a> {
    first: &'a InputEvent,
    last: i64,
    count: i64,
}

impl<'a> Deriver<'a> {
    fn add(&mut self, event: &'a InputEvent) {
        let phase = event.phase.as_deref();
        match event.kind {
            InputEventKind::App => {
                self.close_runs();
                self.close_app(event.t);
                self.app = event.bundle.clone().map(|bundle| Front {
                    bundle,
                    name: event.name.clone(),
                    start: event.t,
                });
            }
            InputEventKind::Gap => {
                self.close_runs();
                self.out.gaps.push(Gap {
                    start: event.t,
                    end: event.until.unwrap_or(event.t),
                    reason: event.reason.clone().unwrap_or_else(|| "unknown".to_owned()),
                });
            }
            InputEventKind::Clipboard => self.clipboard(event),
            InputEventKind::Typing if phase != Some("up") => {
                self.close_sequence();
                self.keystroke(event.t, None);
            }
            InputEventKind::Key if phase == Some("down") => self.key(event),
            InputEventKind::Mouse if phase == Some("down") => self.click(event),
            _ => {}
        }
    }

    fn app_bundle(&self) -> Option<String> {
        self.app.as_ref().map(|app| app.bundle.clone())
    }

    /// No run crosses a change of app or a privacy gap.
    fn close_runs(&mut self) {
        self.close_typing();
        self.close_sequence();
        self.close_burst();
    }

    fn close_app(&mut self, end: i64) {
        self.out.apps.extend(self.app.take().map(|app| AppRange {
            start: app.start,
            end,
            bundle: app.bundle,
            name: app.name,
        }));
    }

    fn close_typing(&mut self) {
        self.out.typing_runs.extend(self.typing.take());
    }

    fn close_sequence(&mut self) {
        let run = self.sequence.take().filter(|run| run.keys.len() >= 2);
        self.out.key_sequences.extend(run);
    }

    fn close_burst(&mut self) {
        let minimum = self.rules.burst_minimum;
        let Some(burst) = self.burst.take().filter(|burst| burst.count >= minimum) else {
            return;
        };
        self.out.click_bursts.push(ClickBurst {
            start: burst.first.t,
            end: burst.last,
            count: burst.count,
            pt: burst.first.pt,
            n: burst.first.n,
            track: burst.first.track.clone(),
            app: self.app_bundle(),
        });
    }

    /// The typing run that a key at `t` continues.
    fn recent_typing(&mut self, t: i64) -> Option<&mut TypingRun> {
        let pause = self.rules.typing_pause;
        self.typing.as_mut().filter(|run| t - run.end <= pause)
    }

    fn keystroke(&mut self, t: i64, typed: Option<&str>) {
        if let Some(run) = self.recent_typing(t) {
            run.end = t;
            run.keystrokes += 1;
            if let Some(typed) = typed {
                run.text.get_or_insert_default().push_str(typed);
            }
            return;
        }
        self.close_typing();
        self.typing = Some(TypingRun {
            start: t,
            end: t,
            text: typed.map(str::to_owned),
            keystrokes: 1,
            submitted: false,
            app: self.app_bundle(),
        });
    }

    fn key(&mut self, event: &InputEvent) {
        let names = event.mods.as_deref().unwrap_or_default();
        let key = event.key.as_deref().unwrap_or_default();
        let code = event.code.unwrap_or(-1);
        let typed = event.chars.as_deref().filter(|chars| !chars.is_empty());
        let mods = Modifiers {
            // On Windows an `opt` that types is AltGr.
            alt_gr: typed.is_some(),
            ..Modifiers::from_names(names)
        };
        if self.is_shortcut(mods, code) {
            self.close_sequence();
            if event.repeat != Some(true) {
                self.out.shortcuts.push(Shortcut {
                    t: event.t,
                    combo: combo(names, key),
                    key: key.to_owned(),
                    mods: names.to_vec(),
                    app: self.app_bundle(),
                });
            }
        } else if key == "Backspace"
            && let Some(run) = self.recent_typing(event.t)
        {
            run.end = event.t;
            run.keystrokes += 1;
            if let Some(written) = &mut run.text {
                text::remove_last(written);
            }
        } else if matches!(key, "Return" | "Enter")
            && let Some(run) = self.recent_typing(event.t)
        {
            run.end = event.t;
            run.submitted = true;
            self.close_typing();
        } else if is_navigation(key) {
            self.close_typing();
            self.navigate(event.t, key);
        } else if let Some(typed) = typed
            && (key == "Space" || special_key(self.rules.platform, code, false).is_none())
        {
            self.close_sequence();
            self.keystroke(event.t, Some(if key == "Space" { " " } else { typed }));
        }
    }

    /// Commands, and on Windows also the clipboard's Shift+Insert and Shift+Delete, which have no Ctrl.
    fn is_shortcut(&self, mods: Modifiers, code: i64) -> bool {
        let platform = self.rules.platform;
        is_command_like(platform, mods, code) || clipboard_op(platform, mods, code, None).is_some()
    }

    fn navigate(&mut self, t: i64, key: &str) {
        let pause = self.rules.sequence_pause;
        if let Some(run) = self.sequence.as_mut().filter(|run| t - run.end <= pause) {
            run.end = t;
            run.keys.push(key.to_owned());
            run.symbols.push(' ');
            run.symbols.push_str(&symbol(key));
            return;
        }
        self.close_sequence();
        self.sequence = Some(KeySequence {
            start: t,
            end: t,
            keys: vec![key.to_owned()],
            symbols: symbol(key),
            app: self.app_bundle(),
        });
    }

    /// Any modifier counts for a click except Fn, so the rule is the same on every system.
    fn click(&mut self, event: &'a InputEvent) {
        let mut mods = event.mods.clone().unwrap_or_default();
        mods.retain(|name| name != "fn");
        if !mods.is_empty() {
            self.out.modified_clicks.push(ModifiedClick {
                t: event.t,
                combo: combo(&mods, "") + "+clic",
                button: event.button.clone().unwrap_or_else(|| "left".to_owned()),
                mods,
                pt: event.pt,
                n: event.n,
                track: event.track.clone(),
                app: self.app_bundle(),
            });
        }
        let Rules {
            burst_interval,
            burst_radius,
            ..
        } = *self.rules;
        let is_near = |first: &InputEvent| match (first.pt, event.pt) {
            (Some([x, y]), Some([to_x, to_y])) => {
                (to_x.0 - x.0).hypot(to_y.0 - y.0) <= burst_radius
            }
            _ => false,
        };
        if let Some(burst) = self
            .burst
            .as_mut()
            .filter(|burst| event.t - burst.last <= burst_interval && is_near(burst.first))
        {
            burst.last = event.t;
            burst.count += 1;
            return;
        }
        self.close_burst();
        self.burst = Some(Burst {
            first: event,
            last: event.t,
            count: 1,
        });
    }

    fn clipboard(&mut self, event: &InputEvent) {
        let op = event.op.as_deref().unwrap_or("change");
        let app = self.app_bundle();
        let items = &mut self.out.clipboard;
        if op == "paste" {
            let paste = ClipboardPaste { t: event.t, app };
            let copied = items
                .iter_mut()
                .rev()
                .find(|item| Some(item.clip) == event.clip);
            if let Some(item) = copied {
                item.pastes.push(paste);
            } else {
                items.push(item(event, "existing", None, vec![paste]));
            }
            return;
        }
        let window = self.rules.copy_repeat_window;
        let repeated = items.last_mut().filter(|last| {
            Some(last.clip) == event.clip && last.pastes.is_empty() && event.t - last.t <= window
        });
        if let Some(last) = repeated {
            last.repeats += 1;
        } else {
            items.push(item(event, op, app, Vec::new()));
        }
    }
}

fn item(
    event: &InputEvent,
    op: &str,
    app: Option<String>,
    pastes: Vec<ClipboardPaste>,
) -> ClipboardItem {
    ClipboardItem {
        clip: event.clip.unwrap_or(0),
        t: event.t,
        op: op.to_owned(),
        repeats: 1,
        kinds: event.kinds.clone().unwrap_or_default(),
        files: event.files.clone(),
        file_count: event.file_count,
        text_chars: event.text_chars,
        preview: event.preview.clone(),
        redacted: event.redacted.clone(),
        app,
        pastes,
    }
}
