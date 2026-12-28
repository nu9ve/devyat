//! Records the microphone and the computer's audio to two WAV files, to try the capture by hand:
//!
//! ```text
//! cargo run --release -p stalker-capture --example record_audio -- 10 prueba [solo=chrome.exe,spotify.exe] [sin=chrome.exe]
//! ```
//!
//! They go to `prueba/sources/mic.wav` and `prueba/sources/system.wav`. Unplugging the microphone or changing the
//! output while it runs shows what the capture tells.

#[cfg(windows)]
fn main() {
    if let Err(error) = windows_only::run() {
        eprintln!("{}", error.message);
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Este ejemplo graba con las APIs de Windows.");
}

#[cfg(windows)]
mod windows_only {
    use stalker_capture::audio::devices::{AudioInputs, InputChoice};
    use stalker_capture::audio::microphone::MicrophoneCapture;
    use stalker_capture::audio::permission::microphone_access;
    use stalker_capture::audio::source::{SourceOptions, SourceReport, SourceWriter};
    use stalker_capture::audio::system::{SystemCapture, SystemOptions};
    use stalker_capture::audio::{AudioBuffer, AudioEvent, AudioSink};
    use stalker_capture::clock::{self, Epoch, TICKS_PER_SECOND};
    use stalker_capture::{Error, Result, code};
    use stalker_session::{RecordingPreset, SystemAudioScope, TrackKind};
    use stalker_voice::decibels;
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    /// Passes everything to the file, and prints what happens to the device.
    struct ToFile {
        name: &'static str,
        writer: Arc<SourceWriter>,
    }

    impl AudioSink for ToFile {
        fn buffer(&self, buffer: AudioBuffer<'_>) {
            self.writer.write(buffer);
        }

        fn event(&self, event: AudioEvent) {
            println!("{}: {event:?}", self.name);
            self.writer.event(event);
        }

        fn ended(&self, error: Error) {
            self.writer.ended(error);
        }
    }

    pub fn run() -> Result<()> {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let seconds: i64 = arguments
            .first()
            .and_then(|argument| argument.parse().ok())
            .unwrap_or(10);
        let folder = Path::new(arguments.get(1).map_or("prueba", String::as_str));
        std::fs::create_dir_all(folder.join("sources")).map_err(|error| {
            Error::new(
                code::WRITER,
                format!("No se pudo crear la carpeta: {error}."),
            )
        })?;
        let mut preset = RecordingPreset::new("Prueba")?;
        for (option, scope) in [
            ("solo=", SystemAudioScope::OnlyApps),
            ("sin=", SystemAudioScope::ExcludeApps),
        ] {
            if let Some(apps) = arguments.iter().find_map(|one| one.strip_prefix(option)) {
                preset.system_audio_scope = scope;
                preset.system_audio_bundle_ids = apps.split(',').map(str::to_owned).collect();
            }
        }
        println!("permiso del micrófono: {:?}", microphone_access());
        println!("{:#?}", AudioInputs::current()?);

        let epoch = Epoch::now();
        let track = |kind, name| {
            SourceWriter::create(
                SourceOptions::new(kind, folder, epoch, &preset),
                move |issue| eprintln!("{name}: {issue}"),
            )
            .map(|writer| ToFile {
                name,
                writer: Arc::new(writer),
            })
        };
        let microphone = track(TrackKind::Microphone, "micrófono")?;
        let system = track(TrackKind::SystemAudio, "computadora")?;
        let writers = [Arc::clone(&microphone.writer), Arc::clone(&system.writer)];
        // One that does not open leaves the other to be tried.
        let microphone = told(MicrophoneCapture::start(
            InputChoice::from(preset.microphone_device_id.as_deref()),
            Arc::new(microphone),
        ));
        let system = told(SystemCapture::start(
            SystemOptions::from(&preset),
            Arc::new(system),
        ));

        while epoch.session(clock::now()) < seconds * TICKS_PER_SECOND {
            std::thread::sleep(Duration::from_millis(500));
            let [microphone, system] = [0, 1].map(|index| decibels(writers[index].take_peak()));
            println!("micrófono {microphone:6.1} dB   computadora {system:6.1} dB");
        }
        let end = clock::now();
        for writer in &writers {
            writer.seal(end);
        }
        drop((microphone, system));
        for writer in &writers {
            print(&writer.finish(end));
        }
        println!("{}", folder.display());
        Ok(())
    }

    fn told<T>(started: Result<T>) -> Option<T> {
        started
            .map_err(|error| eprintln!("{} ({})", error.message, error.code))
            .ok()
    }

    fn print(report: &SourceReport) {
        if report.segments.is_empty() {
            println!("{:?}: no llegó audio", report.kind);
        }
        for segment in &report.segments {
            println!("{segment:#?}");
        }
    }
}
