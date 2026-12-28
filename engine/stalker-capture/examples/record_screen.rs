//! Records the main display to an MP4, to try the capture by hand:
//!
//! ```text
//! cargo run --release -p stalker-capture --example record_screen -- 10 prueba.mp4 [hevc] [tono]
//! ```
//!
//! `tono` adds the audio track with a beep in the first tenth of each second, to check its place in the file.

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
    use stalker_capture::clock::{self, Epoch, TICKS_PER_SECOND};
    use stalker_capture::d3d::Device;
    use stalker_capture::screen::{
        CapturedFrame, ScreenCapture, ScreenOptions, ScreenSink, ask_for_no_border,
    };
    use stalker_capture::sources::{Sources, use_physical_pixels};
    use stalker_capture::video::{ScreenWriter, WriterOptions};
    use stalker_capture::{Error, Result, code};
    use stalker_session::{RecordingPreset, VideoCodec};
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    const SAMPLE_RATE: i64 = 48_000;

    /// Passes each picture to the movie.
    struct ToMovie(Arc<ScreenWriter>);

    impl ScreenSink for ToMovie {
        fn frame(&self, frame: CapturedFrame) {
            self.0.write_frame(frame);
        }

        fn ended(&self, error: Error) {
            eprintln!("{}", error.message);
        }
    }

    pub fn run() -> Result<()> {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let has = |name: &str| arguments.iter().any(|argument| argument == name);
        let seconds: i64 = arguments
            .first()
            .and_then(|argument| argument.parse().ok())
            .unwrap_or(10);
        let path = arguments.get(1).map_or("prueba.mp4", String::as_str);

        use_physical_pixels();
        let mut preset = RecordingPreset::new("Prueba")?;
        if has("hevc") {
            preset.codec = VideoCodec::Hevc;
        }
        let device = Device::new()?;
        let resolution = Sources::for_preset(&preset).resolve(&preset, false)?;
        let target = resolution
            .screens
            .first()
            .ok_or_else(|| Error::new(code::CAPTURE, "No hay ninguna pantalla."))?;
        println!(
            "{} a {} × {} con {}",
            target.screen.label,
            target.screen.width,
            target.screen.height,
            device.adapter()
        );
        println!("sin borde amarillo: {}", ask_for_no_border());

        let options = WriterOptions::new(Path::new(path), &preset, target, has("tono"));
        let writer = ScreenWriter::create(&device, &options, |error| {
            eprintln!("El video se detuvo: {}", error.message);
        })?;
        let writer = Arc::new(writer);
        let epoch = Epoch::now();
        writer.begin(epoch);
        let sink = Arc::new(ToMovie(Arc::clone(&writer)));
        let capture = ScreenCapture::start(&device, target, ScreenOptions::from(&preset), sink)?;
        let mut position = 0;
        while epoch.session(clock::now()) < seconds * TICKS_PER_SECOND {
            if options.has_audio {
                let now = epoch.session(clock::now()) * SAMPLE_RATE / TICKS_PER_SECOND;
                writer.write_audio(&beeps(position, now), position);
                position = now;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let end = clock::now();
        drop(capture);
        let stats = writer.finish(end)?;
        println!("{stats:#?}");
        println!("{path}");
        Ok(())
    }

    /// 880 Hz during the first tenth of each second, in stereo.
    fn beeps(from: i64, to: i64) -> Vec<f32> {
        (from..to)
            .flat_map(|frame| {
                let within = frame % SAMPLE_RATE;
                let angle = within as f32 / SAMPLE_RATE as f32 * 880.0 * std::f32::consts::TAU;
                let level = if within < SAMPLE_RATE / 10 { 0.4 } else { 0.0 };
                [angle.sin() * level; 2]
            })
            .collect()
    }
}
