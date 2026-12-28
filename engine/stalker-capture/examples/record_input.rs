//! Logs keyboard, mouse, app in front and clipboard for some seconds, to try the hooks by hand:
//!
//! ```text
//! cargo run --release -p stalker-capture --example record_input -- 10 [texto] [conservar]
//! ```
//!
//! It prints how many events of each kind there were, and never what was typed or copied. The log goes to a
//! temporary folder that is deleted at the end; `conservar` keeps it. Without `texto` only shortcuts are logged.

#[cfg(windows)]
fn main() {
    if let Err(error) = windows_only::run() {
        eprintln!("{}", error.message);
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Este ejemplo registra con las APIs de Windows.");
}

#[cfg(windows)]
mod windows_only {
    use stalker_capture::clock::{self, Epoch};
    use stalker_capture::input::{InputCapture, InputOptions, input_screen};
    use stalker_capture::sources::{Sources, use_physical_pixels};
    use stalker_capture::{Error, Result, code};
    use stalker_events::{InputEvent, InputEventKind, Platform};
    use stalker_session::{
        ClipboardCapture, InputCaptureSettings, KeyboardCapture, RecordingPreset, Uuid,
    };
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::time::Duration;

    pub fn run() -> Result<()> {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let has = |name: &str| arguments.iter().any(|argument| argument == name);
        let seconds: u64 = arguments
            .first()
            .and_then(|argument| argument.parse().ok())
            .unwrap_or(10);
        let folder =
            std::env::temp_dir().join(format!("stalker-record-input-{}", std::process::id()));
        std::fs::create_dir_all(&folder).map_err(|error| {
            Error::new(
                code::CAPTURE,
                format!("No se pudo crear la carpeta temporal: {error}."),
            )
        })?;
        let result = record(&folder, seconds, has("texto"));
        if has("conservar") {
            println!("{}", folder.display());
        } else {
            // What was typed must not stay behind.
            let _ = std::fs::remove_dir_all(&folder);
        }
        result
    }

    fn record(folder: &Path, seconds: u64, with_text: bool) -> Result<()> {
        use_physical_pixels();
        let sources = Sources::displays_only();
        let resolution = sources.resolve(&RecordingPreset::new("Prueba")?, false)?;
        let mut settings = InputCaptureSettings::new(Platform::Windows);
        settings.keyboard = if with_text {
            KeyboardCapture::All
        } else {
            KeyboardCapture::Shortcuts
        };
        settings.clicks = true;
        settings.scroll = true;
        settings.cursor = true;
        settings.clipboard = ClipboardCapture::Names;
        let screens = resolution
            .screens
            .iter()
            .map(|target| input_screen("screen", target))
            .collect();
        let capture = InputCapture::start(InputOptions {
            session: folder,
            session_id: Uuid::random()?,
            settings,
            epoch: Epoch::now(),
            displays: sources.displays,
            screens,
            own_hotkeys: Vec::new(),
        })?
        .ok_or_else(|| Error::new(code::CAPTURE, "No había nada que registrar."))?;
        println!("Registrando {seconds} s…");
        std::thread::sleep(Duration::from_secs(seconds));
        let summary = capture.stop(clock::now(), None);
        if let Some(problem) = &summary.problem {
            eprintln!("{}", problem.message);
        }
        let contents = stalker_events::read(&folder.join(&summary.relative_path))?;
        println!("{} sucesos", summary.count);
        for (kind, count) in count(&contents.events) {
            println!("{count:>6}  {kind}");
        }
        Ok(())
    }

    /// How many lines of each kind. A gap also says its reason, and the clipboard its gesture.
    fn count(events: &[InputEvent]) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for event in events {
            let detail = match event.kind {
                InputEventKind::Gap => event.reason.as_deref(),
                InputEventKind::Clipboard => event.op.as_deref(),
                _ => None,
            };
            let kind = format!("{:?}", event.kind).to_lowercase();
            let name = detail.map_or(kind.clone(), |detail| format!("{kind} {detail}"));
            *counts.entry(name).or_insert(0) += 1;
        }
        counts
    }
}
