//! The live input layer (spec §6.6.1, §7.16).
//!
//! In M0 the only source is the computer keyboard. Keys are identified by
//! physical position ([`KeyPos`], named after US-QWERTY labels), so the
//! note map sits in the same place on every keyboard layout.

mod keyboard;

pub use keyboard::{ComputerKeyboard, KeyAction, KeyPos, VELOCITY_LEVELS};

/// Note name with octave, middle C (60) = "C4".
pub fn note_name(key: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", NAMES[key as usize % 12], key as i32 / 12 - 1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn note_names() {
        assert_eq!(super::note_name(60), "C4");
        assert_eq!(super::note_name(69), "A4");
        assert_eq!(super::note_name(0), "C-1");
        assert_eq!(super::note_name(61), "C#4");
    }
}
