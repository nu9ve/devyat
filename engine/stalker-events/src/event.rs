use crate::Platform;
use serde::{Deserialize, Serialize};
use stalker_session::{
    ClipboardCapture, InputCaptureSettings, KeyboardCapture, Producer, Real, Uuid,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InputEventKind {
    Key,
    Typing,
    Mods,
    Mouse,
    Move,
    Scroll,
    App,
    Canvas,
    Gap,
    Clipboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Other,
}

impl MouseButton {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Other => "other",
        }
    }
}

/// One item of a copied file list: name and extension only, without path or size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardFile {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ext: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<bool>,
}

/// One line of `events.ndjson`. Which fields a line has depends on its `kind` (docs/input-events.md).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputEvent {
    /// µs since the session epoch: the clock of t=0 of every media file.
    pub t: i64,
    #[serde(rename = "type")]
    pub kind: InputEventKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// The system's virtual key code: Carbon's on the Mac, the VK on Windows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chars: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mods: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clicks: Option<i64>,
    /// Global position, in the unit of [`InputScreen::rect`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pt: Option<[Real; 2]>,
    /// Position inside the recorded screen `track`, 0…1 from its top left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<[Real; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drag: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dx: Option<Real>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dy: Option<Real>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect: Option<[Real; 4]>,
    /// `copy`, `cut`, `paste`, or `change` (copied without a shortcut: menu, drag, another tool).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    /// Content identity within the session: copying the same content again keeps its id, and a paste carries
    /// the id of what was pasted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<ClipboardFile>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_chars: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_lines: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// Why details were withheld: `concealed` or `secretLike`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redacted: Option<String>,
    /// The time is when Stalker noticed the change, not the gesture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approx: Option<bool>,
}

impl InputEvent {
    pub fn new(t: i64, kind: InputEventKind) -> Self {
        Self {
            t,
            kind,
            phase: None,
            code: None,
            key: None,
            chars: None,
            mods: None,
            repeat: None,
            button: None,
            clicks: None,
            pt: None,
            n: None,
            track: None,
            drag: None,
            dx: None,
            dy: None,
            bundle: None,
            name: None,
            pid: None,
            reason: None,
            until: None,
            rect: None,
            op: None,
            clip: None,
            kinds: None,
            files: None,
            file_count: None,
            text_chars: None,
            text_lines: None,
            preview: None,
            redacted: None,
            approx: None,
        }
    }
}

/// A recorded screen: its track and where it was, `[x, y, width, height]` from the main display's top left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputScreen {
    pub track: String,
    pub rect: [Real; 4],
    pub scale: Real,
}

impl InputScreen {
    pub fn new(track: &str, rect: [f64; 4], scale: f64) -> Self {
        Self {
            track: track.to_owned(),
            rect: rect.map(Real),
            scale: Real(scale),
        }
    }
}

/// The first line of `events.ndjson`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputEventsHeader {
    #[serde(rename = "type")]
    pub kind: String,
    pub schema: String,
    pub timescale: i64,
    pub clock: String,
    #[serde(rename = "sessionID")]
    pub session_id: Uuid,
    pub keyboard: KeyboardCapture,
    /// Any of clicks, scroll or cursor: for readers of the first header.
    pub mouse: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clicks: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scroll: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<ClipboardCapture>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard_layout: Option<String>,
    pub screens: Vec<InputScreen>,
    /// Lines are in non-decreasing order of `t`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ordered: Option<bool>,
    /// `physical-fn/1`: modifier snapshots with physical transitions of Fn. Never on Windows, which has no Fn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modifier_tracking: Option<String>,
}

impl InputEventsHeader {
    pub const SCHEMA: &str = "stalker-events/1";
    pub const PHYSICAL_FN: &str = "physical-fn/1";

    /// The header of a session about to log `settings`.
    pub fn new(
        platform: Platform,
        session_id: Uuid,
        settings: &InputCaptureSettings,
        keyboard_layout: Option<String>,
        screens: Vec<InputScreen>,
    ) -> Self {
        let tracks_fn = platform == Platform::Mac && settings.keyboard != KeyboardCapture::Off;
        let clock = match platform {
            Platform::Mac => Producer::MAC.clock,
            Platform::Windows => Producer::QPC,
        };
        Self {
            kind: "header".to_owned(),
            schema: Self::SCHEMA.to_owned(),
            timescale: 1_000_000,
            clock: clock.to_owned(),
            session_id,
            keyboard: settings.keyboard,
            mouse: settings.clicks || settings.scroll || settings.cursor,
            clicks: Some(settings.clicks),
            scroll: Some(settings.scroll),
            cursor: Some(settings.cursor),
            clipboard: Some(settings.clipboard),
            keyboard_layout,
            screens,
            ordered: Some(true),
            modifier_tracking: tracks_fn.then(|| Self::PHYSICAL_FN.to_owned()),
        }
    }

    /// The system that wrote the log, told by its clock: its key codes and shortcuts are read by it.
    pub fn platform(&self) -> Platform {
        if self.clock == Producer::QPC {
            Platform::Windows
        } else {
            Platform::Mac
        }
    }
}
