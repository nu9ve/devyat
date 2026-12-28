//! Which presets can be saved and which can start a recording.

use crate::{
    Canvas, CaptureMode, CaptureRegion, Error, Platform, Real, RecordingPreset, Result,
    SystemAudioScope, VideoCodec, VoiceProcessing, code,
};
use std::collections::HashSet;

fn check(valid: bool, message: &str) -> Result<()> {
    if valid {
        Ok(())
    } else {
        Err(Error::new(code::INVALID_PRESET, message))
    }
}

fn finite(values: &[Real]) -> bool {
    values.iter().all(|value| value.0.is_finite())
}

/// Not blank, and at most `maximum` characters.
fn is_name(name: &str, maximum: usize) -> bool {
    !name.trim().is_empty() && name.chars().count() <= maximum
}

impl CaptureRegion {
    pub fn validate(&self) -> Result<()> {
        check(
            finite(&[self.x, self.y, self.width, self.height])
                && self.x.0 >= 0.0
                && self.y.0 >= 0.0
                && self.width.0 >= 16.0
                && self.height.0 >= 16.0,
            "La región debe tener coordenadas positivas y medir al menos 16 × 16 puntos.",
        )
    }
}

impl Canvas {
    pub fn validate(&self) -> Result<()> {
        const TOLERANCE: f64 = 1e-6;
        check(
            is_name(&self.name, 60)
                && finite(&[self.x, self.y, self.width, self.height])
                && self.x.0 >= 0.0
                && self.y.0 >= 0.0
                && self.width.0 > 0.01
                && self.height.0 > 0.01
                && self.x.0 + self.width.0 <= 1.0 + TOLERANCE
                && self.y.0 + self.height.0 <= 1.0 + TOLERANCE,
            "Cada vista necesita nombre y un rectángulo normalizado dentro de 0…1.",
        )
    }
}

impl VoiceProcessing {
    pub fn validate(&self) -> Result<()> {
        check(
            (0..64).contains(&self.channel.unwrap_or(0))
                && Self::GAIN_RANGE.contains(&self.gain_db.0)
                && Self::TARGET_RANGE.contains(&self.target_db.0),
            "Procesamiento de voz fuera de rango (entrada, ganancia o nivel objetivo).",
        )
    }
}

impl RecordingPreset {
    /// The rules of a preset. Without `require_target` it is a draft that can be saved: a window or an app may
    /// still be missing.
    pub fn validate(&self, require_target: bool) -> Result<()> {
        check(
            is_name(&self.name, 100),
            "El preset necesita un nombre de hasta 100 caracteres.",
        )?;
        check(
            [24, 25, 30, 50, 60].contains(&self.frames_per_second)
                && (640..=7680).contains(&self.maximum_dimension)
                && (2..=120).contains(&self.video_bitrate_mbps),
            "Resolución, cuadros por segundo o bitrate fuera del rango permitido.",
        )?;
        // Hardware H.264 encoders end around 4096 px; HEVC goes further. Falling back to software would burn CPU
        // without a word, so the preset refuses it.
        check(
            self.codec == VideoCodec::Hevc || self.maximum_dimension <= 4096,
            "H.264 por hardware admite hasta 4096 px. Usa HEVC o reduce la dimensión máxima.",
        )?;
        check(
            Self::COUNTDOWN_CHOICES.contains(&self.countdown_seconds),
            "Cuenta regresiva no válida.",
        )?;
        if self.capture_mode == CaptureMode::Region {
            self.region.validate()?;
        }
        self.voice.validate()?;
        if self.capture_mode == CaptureMode::Window && require_target {
            let chosen =
                |value: &Option<String>| value.as_deref().is_some_and(|text| !text.is_empty());
            check(
                chosen(&self.window_application_bundle_id) && chosen(&self.window_title),
                "Selecciona una ventana antes de grabar.",
            )?;
        }
        self.validate_displays()?;
        let mut ids = HashSet::new();
        check(
            self.canvases.len() <= 12 && self.canvases.iter().all(|canvas| ids.insert(&canvas.id)),
            "Hasta 12 vistas con identificadores únicos.",
        )?;
        self.canvases.iter().try_for_each(Canvas::validate)?;
        check(
            self.system_audio_bundle_ids.len() <= 50 && self.input.excluded_bundle_ids.len() <= 50,
            "Demasiadas apps en la lista.",
        )?;
        let no_app = self.system_audio_enabled
            && self.system_audio_scope == SystemAudioScope::OnlyApps
            && self.system_audio_bundle_ids.is_empty();
        check(
            !require_target || !no_app,
            "Elige al menos una app para “sólo audio de estas apps”.",
        )
    }

    fn validate_displays(&self) -> Result<()> {
        let extra = &self.additional_display_uuids;
        let mut seen = HashSet::new();
        check(
            extra.len() <= 3
                && extra
                    .iter()
                    .all(|display| !display.is_empty() && seen.insert(display)),
            "Se pueden añadir hasta 3 pantallas adicionales distintas.",
        )?;
        // Extra displays stay in the preset, but only a display recording uses them.
        let repeated = self
            .display_uuid
            .as_ref()
            .is_some_and(|primary| extra.contains(primary));
        check(
            self.capture_mode != CaptureMode::Display || !repeated,
            "La pantalla principal no puede repetirse como adicional.",
        )
    }

    /// Whether this preset can start a recording on `platform`. Windows leaves out the sound of one app per
    /// capture, so a preset that excludes several, made on the Mac, asks to choose.
    pub fn can_record(&self, platform: Platform) -> Result<()> {
        self.validate(true)?;
        let excludes_several = self.system_audio_enabled
            && self.system_audio_scope == SystemAudioScope::ExcludeApps
            && self.system_audio_bundle_ids.len() > 1;
        check(
            platform != Platform::Windows || !excludes_several,
            "En Windows sólo se puede excluir el audio de una app. Deja una en la lista.",
        )
    }
}

/// Size of the picture: the source's shape, never enlarged, at most `maximum` on its longer side and even on
/// both.
pub fn video_dimensions(width: f64, height: f64, maximum: i64) -> Result<(i64, i64)> {
    check(
        width.is_finite() && height.is_finite() && width >= 16.0 && height >= 16.0 && maximum >= 16,
        "La fuente no tiene dimensiones válidas.",
    )?;
    let scale = (maximum as f64 / width.max(height)).min(1.0);
    let even = |side: f64| ((side * scale / 2.0).floor() as i64 * 2).max(2);
    Ok((even(width), even(height)))
}
