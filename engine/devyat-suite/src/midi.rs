//! The MIDI system of this computer, through the core's `nu9ve-midi`: ports by name, input stamped with the clock of
//! the session, and the lights. Another app may hold a port: WinMM gives most of them to one app at a time.

pub use nu9ve_midi::{
    ActionState, Address, Color, Control, DeviceMap, Explorer, Gesture, Key, Kind, Light,
    LightBoard, MapFile, Mapping, Message, MidiSystem, Motion, PortEvent, Profile, Reader, Reading,
    Rgb, Sink, Want, Zone, ZoneWhen,
};
use std::io;

/// Opens the system for the app called `name`. It reports the ports present, and then each one that comes or goes.
#[cfg(windows)]
pub fn system(name: &str, sink: Sink) -> io::Result<Box<dyn MidiSystem>> {
    Ok(Box::new(nu9ve_midi::winmm::WinMidi::new(name, sink)?))
}

#[cfg(not(windows))]
pub fn system(_: &str, _: Sink) -> io::Result<Box<dyn MidiSystem>> {
    Ok(Box::new(nu9ve_midi::NoMidi))
}

/// Whether a port did not open because another app has it. `nu9ve-midi` gives WinMM's status only in the text:
/// `MMSYSERR_ALLOCATED`, or the `MMSYSERR_NOMEM` that some drivers answer instead.
pub fn is_taken(error: &io::Error) -> bool {
    let text = error.to_string();
    let status = text.rsplit_once("MMRESULT ").map(|(_, status)| status);
    matches!(status, Some("4" | "7"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_of_another_app_is_told_from_the_rest() {
        let refused = |text: &str| is_taken(&io::Error::other(text.to_owned()));
        assert!(refused("midiInOpen: MMRESULT 4"));
        assert!(refused("midiInOpen: MMRESULT 7"));
        assert!(!refused("midiInOpen: MMRESULT 2"));
        assert!(!refused("no MIDI source LPX"));
    }
}
