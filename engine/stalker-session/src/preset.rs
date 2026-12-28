//! The recording preset, as `presets.json` and every manifest carry it. Only its data: which presets can start
//! a recording is in `rules.rs`.

use crate::{Real, Result, Uuid};
use serde::{Deserialize, Deserializer, Serialize};
use std::ops::RangeInclusive;

/// The system a preset is made for. It changes the defaults of a new one and what can be recorded, never the
/// format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
}

impl Platform {
    /// The one this build runs on.
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Mac
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VideoCodec {
    H264,
    Hevc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptureMode {
    Display,
    Window,
    Region,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SystemAudioScope {
    #[default]
    All,
    OnlyApps,
    ExcludeApps,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyboardCapture {
    #[default]
    Off,
    Shortcuts,
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClipboardCapture {
    #[default]
    Off,
    Names,
    Preview,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VoiceLevelMode {
    #[default]
    Off,
    Manual,
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MicrophonePurpose {
    #[default]
    Voice,
    SyncReference,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureRegion {
    pub x: Real,
    pub y: Real,
    pub width: Real,
    pub height: Real,
}

/// A named crop over the primary screen, normalized 0…1 from its top left. Metadata only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    pub id: Uuid,
    pub name: String,
    pub x: Real,
    pub y: Real,
    pub width: Real,
    pub height: Real,
}

/// The opt-in input log. Each signal is turned on separately.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "StoredInput")]
pub struct InputCaptureSettings {
    pub keyboard: KeyboardCapture,
    pub clicks: bool,
    pub scroll: bool,
    pub cursor: bool,
    pub clipboard: ClipboardCapture,
    /// Nothing is logged while one of these apps is in front.
    #[serde(rename = "excludedBundleIDs")]
    pub excluded_bundle_ids: Vec<String>,
}

impl Default for InputCaptureSettings {
    fn default() -> Self {
        StoredInput::default().into()
    }
}

impl InputCaptureSettings {
    /// Password managers of the Mac, by bundle id. Also what an absent key means, on any system.
    pub const MAC_EXCLUSIONS: &[&str] = &[
        "com.1password.1password",
        "com.agilebits.onepassword7",
        "com.bitwarden.desktop",
        "com.apple.keychainaccess",
        "com.apple.Passwords",
    ];
    /// Password managers of Windows and its own credentials dialog, by executable, in lowercase. A packaged
    /// app is also known by its AppUserModelID, so the input log compares both with this list.
    pub const WINDOWS_EXCLUSIONS: &[&str] = &[
        "1password.exe",
        "bitwarden.exe",
        "keepassxc.exe",
        "keepass.exe",
        "nordpass.exe",
        "keeperpasswordmanager.exe",
        "credentialuibroker.exe",
    ];

    /// Everything off, with the exclusions of `platform`.
    pub fn new(platform: Platform) -> Self {
        Self {
            excluded_bundle_ids: Self::default_exclusions(platform),
            ..Self::default()
        }
    }

    pub fn default_exclusions(platform: Platform) -> Vec<String> {
        let apps = match platform {
            Platform::Mac => Self::MAC_EXCLUSIONS,
            Platform::Windows => Self::WINDOWS_EXCLUSIONS,
        };
        apps.iter().map(|&app| app.to_owned()).collect()
    }

    /// Whether any signal of the mouse is on.
    pub fn mouse(&self) -> bool {
        self.clicks || self.scroll || self.cursor
    }

    pub fn is_enabled(&self) -> bool {
        self.keyboard != KeyboardCapture::Off
            || self.mouse()
            || self.clipboard != ClipboardCapture::Off
    }
}

/// What a manifest may hold: 0.3.0 had one `mouse` switch for clicks, scroll and cursor.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredInput {
    keyboard: Option<KeyboardCapture>,
    mouse: Option<bool>,
    clicks: Option<bool>,
    scroll: Option<bool>,
    cursor: Option<bool>,
    clipboard: Option<ClipboardCapture>,
    #[serde(rename = "excludedBundleIDs")]
    excluded_bundle_ids: Option<Vec<String>>,
}

impl From<StoredInput> for InputCaptureSettings {
    fn from(stored: StoredInput) -> Self {
        let mouse = stored.mouse.unwrap_or(false);
        Self {
            keyboard: stored.keyboard.unwrap_or_default(),
            clicks: stored.clicks.unwrap_or(mouse),
            scroll: stored.scroll.unwrap_or(mouse),
            cursor: stored.cursor.unwrap_or(mouse),
            clipboard: stored.clipboard.unwrap_or_default(),
            excluded_bundle_ids: stored
                .excluded_bundle_ids
                .unwrap_or_else(|| Self::default_exclusions(Platform::Mac)),
        }
    }
}

/// How the voice file is rendered from the microphone's sources, which are never processed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceProcessing {
    /// Device input rendered as mono, from 0. `None` keeps every channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<i64>,
    pub level: VoiceLevelMode,
    #[serde(rename = "gainDB")]
    pub gain_db: Real,
    #[serde(rename = "targetDB")]
    pub target_db: Real,
    pub limiter: bool,
}

impl Default for VoiceProcessing {
    fn default() -> Self {
        Self {
            channel: None,
            level: VoiceLevelMode::Off,
            gain_db: Real(0.0),
            target_db: Real(-12.0),
            limiter: true,
        }
    }
}

impl VoiceProcessing {
    /// Where the limiter stops the peaks, in dBFS.
    pub const CEILING_DB: f64 = -1.0;
    pub const GAIN_RANGE: RangeInclusive<f64> = -12.0..=36.0;
    pub const TARGET_RANGE: RangeInclusive<f64> = -24.0..=-6.0;

    /// Whether the voice file differs from a plain copy of the source.
    pub fn is_active(&self) -> bool {
        self.channel.is_some() || self.level != VoiceLevelMode::Off
    }
}

/// Keys that 0.2 did not write are optional here and take the defaults of [`RecordingPreset::new`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingPreset {
    pub id: Uuid,
    pub name: String,
    pub capture_mode: CaptureMode,
    #[serde(rename = "displayUUID", skip_serializing_if = "Option::is_none")]
    pub display_uuid: Option<String>,
    #[serde(
        rename = "additionalDisplayUUIDs",
        default,
        deserialize_with = "or_default"
    )]
    pub additional_display_uuids: Vec<String>,
    #[serde(
        rename = "windowApplicationBundleID",
        skip_serializing_if = "Option::is_none"
    )]
    pub window_application_bundle_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    pub region: CaptureRegion,
    #[serde(default, deserialize_with = "or_default")]
    pub canvases: Vec<Canvas>,
    pub microphone_enabled: bool,
    #[serde(rename = "microphoneDeviceID", skip_serializing_if = "Option::is_none")]
    pub microphone_device_id: Option<String>,
    #[serde(default, deserialize_with = "or_default")]
    pub microphone_purpose: MicrophonePurpose,
    #[serde(default, deserialize_with = "or_default")]
    pub voice: VoiceProcessing,
    pub system_audio_enabled: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub system_audio_scope: SystemAudioScope,
    #[serde(
        rename = "systemAudioBundleIDs",
        default,
        deserialize_with = "or_default"
    )]
    pub system_audio_bundle_ids: Vec<String>,
    pub codec: VideoCodec,
    pub frames_per_second: i64,
    pub maximum_dimension: i64,
    pub video_bitrate_mbps: i64,
    pub shows_cursor: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub shows_mouse_clicks: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub input: InputCaptureSettings,
    #[serde(default, deserialize_with = "or_default")]
    pub compress_audio_backups: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub backup_all_inputs: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub countdown_seconds: i64,
}

impl RecordingPreset {
    /// The seconds a recording may wait before it starts.
    pub const COUNTDOWN_CHOICES: [i64; 4] = [0, 3, 5, 10];

    /// [`Self::new`] with the defaults of `platform`.
    pub fn for_platform(name: &str, platform: Platform) -> Result<Self> {
        Ok(Self {
            input: InputCaptureSettings::new(platform),
            ..Self::new(name)?
        })
    }

    /// Extra displays that are recorded: they stay in the preset, but only a display recording uses them.
    pub fn active_additional_displays(&self) -> &[String] {
        if self.capture_mode == CaptureMode::Display {
            &self.additional_display_uuids
        } else {
            &[]
        }
    }

    /// The defaults of a new preset of the Mac, with a random id.
    pub fn new(name: &str) -> Result<Self> {
        Ok(Self {
            id: Uuid::random()?,
            name: name.to_owned(),
            capture_mode: CaptureMode::Display,
            display_uuid: None,
            additional_display_uuids: Vec::new(),
            window_application_bundle_id: None,
            window_title: None,
            region: CaptureRegion {
                x: Real(0.0),
                y: Real(0.0),
                width: Real(1280.0),
                height: Real(720.0),
            },
            canvases: Vec::new(),
            microphone_enabled: true,
            microphone_device_id: None,
            microphone_purpose: MicrophonePurpose::Voice,
            voice: VoiceProcessing::default(),
            system_audio_enabled: true,
            system_audio_scope: SystemAudioScope::All,
            system_audio_bundle_ids: Vec::new(),
            codec: VideoCodec::H264,
            frames_per_second: 30,
            maximum_dimension: 3840,
            video_bitrate_mbps: 24,
            shows_cursor: true,
            shows_mouse_clicks: false,
            input: InputCaptureSettings::default(),
            compress_audio_backups: false,
            backup_all_inputs: false,
            countdown_seconds: 0,
        })
    }
}

/// Swift's `decodeIfPresent(…) ?? default`: an absent key and a `null` are the same.
pub(crate) fn or_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}
