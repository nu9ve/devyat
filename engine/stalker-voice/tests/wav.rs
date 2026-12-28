//! WAV files while they are written, after a cut, and past 4 GB.

mod common;

use common::*;
use stalker_voice::*;
use std::fs;
use tempfile::tempdir;

const FORMATS: [SampleFormat; 4] = [
    SampleFormat::Pcm16,
    SampleFormat::Pcm24,
    SampleFormat::Pcm32,
    SampleFormat::Float32,
];

#[test]
fn every_format_comes_back_as_it_was() {
    let folder = tempdir().unwrap();
    for sample in FORMATS {
        for channels in [1_u16, 2, 6] {
            let path = folder.path().join(format!("{sample:?}-{channels}.wav"));
            let format = wave(48_000, channels, sample);
            // Values that every format can hold exactly.
            let samples: Vec<f32> = (0..usize::from(channels) * 1001)
                .map(|index| ((index * 37) % 65_536) as f32 / 32_768.0 - 1.0)
                .collect();
            let mut file = WavWriter::create(&path, format).unwrap();
            for part in samples.chunks(usize::from(channels) * 100) {
                file.write(part).unwrap();
            }
            assert_eq!(file.finish().unwrap(), 1001);
            assert_eq!(read_all(&path), (format, samples));
            // The sizes of a finished file are exact, with the byte that an odd length needs.
            let bytes = fs::read(&path).unwrap();
            assert_eq!(&bytes[..4], b"RIFF");
            assert_eq!(&bytes[12..16], b"JUNK");
            let riff = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
            assert_eq!(riff as usize + 8, bytes.len());
        }
    }
}

#[test]
fn sixteen_bits_are_written_as_they_come_and_full_scale_does_not_wrap() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("a.wav");
    let mut file = WavWriter::create(&path, wave(8_000, 1, SampleFormat::Pcm16)).unwrap();
    file.write_i16(&[i16::MIN, -1, 0, 1, i16::MAX]).unwrap();
    file.write(&[2.0, -2.0, f32::NAN]).unwrap();
    file.finish().unwrap();
    let values: Vec<_> = read_all(&path)
        .1
        .iter()
        .map(|sample| (sample * 32_768.0) as i32)
        .collect();
    assert_eq!(values, [-32_768, -1, 0, 1, 32_767, 32_767, -32_768, 0]);

    let mut file = WavWriter::create(
        &folder.path().join("b.wav"),
        wave(8_000, 2, SampleFormat::Pcm24),
    )
    .unwrap();
    let error = file.write_i16(&[0, 0]).unwrap_err();
    assert_eq!(error.code, code::INVALID_AUDIO);
    assert!(file.write(&[0.0; 3]).is_err(), "half a frame");
}

#[test]
fn a_file_is_never_replaced_and_a_silent_source_leaves_none() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("system.wav");
    let format = wave(48_000, 2, SampleFormat::Float32);
    let file = WavWriter::create(&path, format).unwrap();
    assert!(WavWriter::create(&path, format).is_err());
    file.discard().unwrap();
    assert!(!path.exists());
}

#[test]
fn a_cut_leaves_everything_that_was_written() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("mic.wav");
    let format = wave(1_000, 2, SampleFormat::Pcm24);
    let samples = tones(2_300, 1_000, &[(100.0, 0.5), (50.0, 0.25)]);
    let mut file = WavWriter::create(&path, format).unwrap();
    for part in samples.chunks(200) {
        file.write(part).unwrap();
    }
    // The process dies here: no `finish`. The header is from the last whole second.
    drop(file);
    let bytes = fs::read(&path).unwrap();
    let riff = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize + 8;
    assert_eq!(bytes.len() - riff, 300 * 6);
    assert_eq!(WavReader::open(&path).unwrap().frames(), 2_300);

    // Half a frame at the end does not count.
    fs::write(&path, &bytes[..bytes.len() - 4]).unwrap();
    assert_eq!(WavReader::open(&path).unwrap().frames(), 2_299);
    // Nor does what the header promises and is not there.
    fs::write(&path, &bytes[..riff - 600]).unwrap();
    assert_eq!(WavReader::open(&path).unwrap().frames(), 1_900);
    // Without a single second, the header still says nothing.
    let path = folder.path().join("short.wav");
    let mut file = WavWriter::create(&path, format).unwrap();
    file.write(&samples[..100]).unwrap();
    drop(file);
    assert_eq!(WavReader::open(&path).unwrap().frames(), 50);
}

#[test]
fn past_the_limit_the_header_is_rf64_and_the_audio_stays_in_place() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("long.wav");
    let format = wave(1_000, 1, SampleFormat::Pcm16);
    let samples = tones(5_000, 1_000, &[(10.0, 0.5)]);
    // Five seconds of 2,000 bytes: from the third one, over the limit.
    let mut file = WavWriter::create_with(&path, format, 5_000).unwrap();
    file.write(&samples[..2_000]).unwrap();
    assert_eq!(&fs::read(&path).unwrap()[..4], b"RIFF");
    file.write(&samples[2_000..]).unwrap();
    file.finish().unwrap();

    let bytes = fs::read(&path).unwrap();
    assert_eq!(&bytes[..4], b"RF64");
    assert_eq!(bytes[4..8], [0xFF; 4]);
    assert_eq!(&bytes[12..16], b"ds64");
    let long = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    assert_eq!(long(20), bytes.len() as u64 - 8);
    assert_eq!((long(28), long(36)), (10_000, 5_000));
    let (read, back) = read_all(&path);
    assert_eq!((read, back.len()), (format, 5_000));
    assert!((back[4_025] - samples[4_025]).abs() < 1e-4);

    // Four hours of six inputs at 96 kHz, without writing them.
    let six = wave(96_000, 6, SampleFormat::Pcm32);
    let data = 4 * 3_600 * 96_000 * 24;
    let start = wav::header(six, data, wav::RF64_FROM);
    assert_eq!(&start[..4], b"RF64");
    assert_eq!(start.len(), wav::header(six, 0, wav::RF64_FROM).len());
    assert_eq!(start[28..36], data.to_le_bytes());
}

#[test]
fn other_chunks_are_skipped_and_other_files_refused() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("a.wav");
    let mut bytes = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
    bytes.extend([1, 0, 1, 0, 0x40, 0x1F, 0, 0, 0x80, 0x3E, 0, 0, 2, 0, 16, 0]);
    bytes.extend(b"data\x04\0\0\0\0\x40\0\xC0id3 \x02\0\0\0zz");
    let riff = bytes.len() as u32 - 8;
    bytes[4..8].copy_from_slice(&riff.to_le_bytes());
    fs::write(&path, &bytes).unwrap();
    // What comes after the audio is not audio.
    let expected = (wave(8_000, 1, SampleFormat::Pcm16), vec![0.5, -0.5]);
    assert_eq!(read_all(&path), expected);

    for other in [&b"OggS"[..], b"RIFF\0\0\0\0AVI fmt ", &bytes[..40]] {
        fs::write(&path, other).unwrap();
        let error = WavReader::open(&path).unwrap_err();
        assert_eq!(error.code, code::INVALID_AUDIO);
    }
}

#[test]
fn seeking_reads_from_that_frame() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("a.wav");
    let samples: Vec<f32> = (0..200).map(|index| index as f32 / 256.0).collect();
    let mut file = WavWriter::create(&path, wave(100, 2, SampleFormat::Pcm16)).unwrap();
    file.write(&samples).unwrap();
    file.finish().unwrap();
    let mut reader = WavReader::open(&path).unwrap();
    let mut read = Vec::new();
    reader.seek(90).unwrap();
    assert_eq!(reader.read(6, &mut read).unwrap(), 6);
    assert_eq!(read, samples[180..192]);
    assert_eq!(reader.position(), 96);
    assert_eq!(reader.read(6, &mut read).unwrap(), 4);
    assert_eq!(reader.read(6, &mut read).unwrap(), 0);
    reader.seek(1_000).unwrap();
    assert_eq!(reader.position(), 100);
}

#[test]
fn each_buffer_goes_at_its_instant_of_the_session() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("system.wav");
    let mut file = WavWriter::create(&path, wave(1_000, 1, SampleFormat::Pcm16)).unwrap();
    let buffer = [0.5_f32; 100];
    // Nothing sounded for 2.5 s.
    let placed = file.write_at(2_500, &buffer).unwrap();
    assert_eq!((placed.silence, placed.skipped), (2_500, 0));
    // One frame of jitter is not a gap.
    assert_eq!(file.write_at(2_601, &buffer).unwrap(), Placed::default());
    // 300 ms without audio are.
    assert_eq!(file.write_at(3_000, &buffer).unwrap().silence, 300);
    // And what the file already has is not written twice.
    assert_eq!(file.write_at(2_950, &buffer).unwrap().skipped, 100);
    assert_eq!(file.frames(), 3_100);
    assert_eq!(file.pad_to(4_000).unwrap(), 900);
    assert_eq!(file.pad_to(3_000).unwrap(), 0);
    assert_eq!(file.finish().unwrap(), 4_000);
    let samples = read_all(&path).1;
    let sounds = |from: usize, to: usize| samples[from..to].iter().all(|sample| *sample == 0.5);
    let is_silent = |from: usize, to: usize| samples[from..to].iter().all(|sample| *sample == 0.0);
    assert!(is_silent(0, 2_500) && sounds(2_500, 2_700));
    assert!(is_silent(2_700, 3_000) && sounds(3_000, 3_100) && is_silent(3_100, 4_000));
}

#[test]
fn a_device_clock_that_drifts_stays_with_the_session() {
    let folder = tempdir().unwrap();
    for (name, frames) in [("fast.wav", 48_010), ("slow.wav", 47_990)] {
        // A device that says 48 kHz and gives 10 frames more, or less, each second: one minute of it.
        let path = folder.path().join(name);
        let mut file = WavWriter::create(&path, wave(48_000, 1, SampleFormat::Float32)).unwrap();
        let samples = tones(frames * 60, 48_000, &[(440.0, 0.5)]);
        let mut read = 0;
        for buffer in samples.chunks(480) {
            let at = read as u64 * 48_000 / frames as u64;
            let placed = file.write_at(at, buffer).unwrap();
            assert_eq!((placed.silence, placed.skipped), (0, 0));
            read += buffer.len();
        }
        let end = file.finish().unwrap();
        assert!(end.abs_diff(60 * 48_000) <= 100, "{name}: {end}");
        // The correction leaves no step in the wave.
        let samples = read_all(&path).1;
        let steepest = samples
            .windows(2)
            .fold(0.0_f32, |step, pair| step.max((pair[1] - pair[0]).abs()));
        assert!(steepest < 0.03, "{name}: {steepest}");
    }
}
