//! The computer keyboard as an instrument: tracker-style two-row layout.
//!
//! ```text
//!   2   3       5   6   7       9   0       =      black keys
//! Q   W   E   R   T   Y   U   I   O   P   [   ]    white keys, base octave + 1
//!
//!   S   D       G   H   J       L   ;              black keys
//! Z   X   C   V   B   N   M   ,   .   /            white keys, base octave
//! ```

/// Physical key positions, named after their US-QWERTY labels.
#[rustfmt::skip]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeyPos {
    Q, W, E, R, T, Y, U, I, O, P, OpenBracket, CloseBracket,
    Num2, Num3, Num5, Num6, Num7, Num9, Num0, Equals,
    Z, X, C, V, B, N, M, Comma, Period, Slash,
    S, D, G, H, J, L, Semicolon,
    /// Positions without a note; they do nothing in play mode.
    Num1, Num4, Num8, Minus, A, F, K, Quote,
}

impl KeyPos {
    /// Semitones above the base octave's C, or `None` for free keys.
    #[rustfmt::skip]
    pub fn semitone(self) -> Option<u8> {
        use KeyPos::*;
        Some(match self {
            Z => 0, S => 1, X => 2, D => 3, C => 4, V => 5, G => 6, B => 7, H => 8, N => 9,
            J => 10, M => 11, Comma => 12, L => 13, Period => 14, Semicolon => 15, Slash => 16,
            Q => 12, Num2 => 13, W => 14, Num3 => 15, E => 16, R => 17, Num5 => 18, T => 19,
            Num6 => 20, Y => 21, Num7 => 22, U => 23, I => 24, Num9 => 25, O => 26, Num0 => 27,
            P => 28, OpenBracket => 29, Equals => 30, CloseBracket => 31,
            Num1 | Num4 | Num8 | Minus | A | F | K | Quote => return None,
        })
    }

    /// The US-QWERTY label (layout-specific labels come with XKB support).
    #[rustfmt::skip]
    pub fn label(self) -> &'static str {
        use KeyPos::*;
        match self {
            Q => "Q", W => "W", E => "E", R => "R", T => "T", Y => "Y", U => "U", I => "I",
            O => "O", P => "P", OpenBracket => "[", CloseBracket => "]", Num2 => "2", Num3 => "3",
            Num5 => "5", Num6 => "6", Num7 => "7", Num9 => "9", Num0 => "0", Equals => "=",
            Z => "Z", X => "X", C => "C", V => "V", B => "B", N => "N", M => "M", Comma => ",",
            Period => ".", Slash => "/", S => "S", D => "D", G => "G", H => "H", J => "J",
            L => "L", Semicolon => ";", Num1 => "1", Num4 => "4", Num8 => "8", Minus => "-",
            A => "A", F => "F", K => "K", Quote => "'",
        }
    }

    /// Every note key, for drawing the on-screen keyboard.
    #[rustfmt::skip]
    pub const NOTE_KEYS: [KeyPos; 37] = {
        use KeyPos::*;
        [
            Z, S, X, D, C, V, G, B, H, N, J, M, Comma, L, Period, Semicolon, Slash,
            Q, Num2, W, Num3, E, R, Num5, T, Num6, Y, Num7, U, I, Num9, O, Num0, P,
            OpenBracket, Equals, CloseBracket,
        ]
    };
}

/// Velocity steps for the ↑/↓ keys.
pub const VELOCITY_LEVELS: [u8; 8] = [16, 32, 48, 64, 80, 100, 112, 127];

/// What a key press or release should do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum KeyAction {
    NoteOn { key: u8, velocity: f32 },
    NoteOff { key: u8 },
}

/// State of the computer-keyboard instrument.
#[derive(Clone, Debug)]
pub struct ComputerKeyboard {
    /// Octave of the lower row's C (C4 = middle C = MIDI 60).
    octave: i8,
    velocity_level: usize,
    /// Keys held down and the note each one started.
    held: Vec<(KeyPos, u8)>,
}

impl Default for ComputerKeyboard {
    fn default() -> Self {
        Self {
            octave: 3,
            velocity_level: 5,
            held: Vec::new(),
        }
    }
}

impl ComputerKeyboard {
    pub const MIN_OCTAVE: i8 = -1;
    /// Highest octave that keeps the top key (base + 31) within MIDI range.
    pub const MAX_OCTAVE: i8 = 7;

    pub fn octave(&self) -> i8 {
        self.octave
    }

    pub fn velocity(&self) -> u8 {
        VELOCITY_LEVELS[self.velocity_level]
    }

    /// MIDI note of the lower row's C.
    pub fn base_note(&self) -> u8 {
        (12 * (self.octave as i32 + 1)) as u8
    }

    /// The note a key would play right now.
    pub fn note_for(&self, pos: KeyPos) -> Option<u8> {
        pos.semitone().map(|s| self.base_note() + s)
    }

    pub fn is_held(&self, pos: KeyPos) -> bool {
        self.held.iter().any(|(p, _)| *p == pos)
    }

    /// Notes currently held, for lighting the on-screen keyboard.
    pub fn held_notes(&self) -> impl Iterator<Item = u8> + '_ {
        self.held.iter().map(|(_, n)| *n)
    }

    pub fn octave_down(&mut self) {
        self.octave = (self.octave - 1).max(Self::MIN_OCTAVE);
    }

    pub fn octave_up(&mut self) {
        self.octave = (self.octave + 1).min(Self::MAX_OCTAVE);
    }

    pub fn velocity_down(&mut self) {
        self.velocity_level = self.velocity_level.saturating_sub(1);
    }

    pub fn velocity_up(&mut self) {
        self.velocity_level = (self.velocity_level + 1).min(VELOCITY_LEVELS.len() - 1);
    }

    /// A key went down. Repeats of a held key (auto-repeat) do nothing.
    pub fn press(&mut self, pos: KeyPos) -> Option<KeyAction> {
        if self.is_held(pos) {
            return None;
        }
        let key = self.note_for(pos)?;
        self.held.push((pos, key));
        Some(KeyAction::NoteOn {
            key,
            velocity: self.velocity() as f32 / 127.0,
        })
    }

    /// A key went up. The note is released with the pitch it started at,
    /// even if the octave changed meanwhile, and only once no other held
    /// key plays the same note (the two rows overlap).
    pub fn release(&mut self, pos: KeyPos) -> Option<KeyAction> {
        let i = self.held.iter().position(|(p, _)| *p == pos)?;
        let (_, key) = self.held.remove(i);
        if self.held.iter().any(|(_, n)| *n == key) {
            return None;
        }
        Some(KeyAction::NoteOff { key })
    }

    /// Forgets all held keys (focus loss, leaving play mode). The caller
    /// sends a single all-notes-off to the engine.
    pub fn release_all(&mut self) {
        self.held.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_the_spec() {
        let kb = ComputerKeyboard::default();
        assert_eq!(kb.note_for(KeyPos::Z), Some(48), "Z = C3");
        assert_eq!(kb.note_for(KeyPos::Q), Some(60), "Q = C4");
        assert_eq!(kb.note_for(KeyPos::Num2), Some(61));
        assert_eq!(kb.note_for(KeyPos::CloseBracket), Some(79), "] = G5");
        assert_eq!(kb.note_for(KeyPos::Slash), Some(64), "/ = E4");
        assert_eq!(kb.note_for(KeyPos::Num4), None, "free key");
        // Black keys sit between the right white keys.
        let black = [
            KeyPos::S,
            KeyPos::D,
            KeyPos::G,
            KeyPos::H,
            KeyPos::J,
            KeyPos::Num2,
            KeyPos::Num7,
            KeyPos::Equals,
        ];
        for k in black {
            let n = kb.note_for(k).unwrap() % 12;
            assert!([1, 3, 6, 8, 10].contains(&n), "{k:?} is a black key");
        }
        let all: std::collections::HashSet<_> = KeyPos::NOTE_KEYS.iter().collect();
        assert_eq!(all.len(), 37);
        assert!(KeyPos::NOTE_KEYS.iter().all(|k| k.semitone().is_some()));
    }

    #[test]
    fn repeat_presses_are_ignored() {
        let mut kb = ComputerKeyboard::default();
        assert!(kb.press(KeyPos::Z).is_some());
        assert_eq!(kb.press(KeyPos::Z), None);
        assert_eq!(kb.release(KeyPos::Z), Some(KeyAction::NoteOff { key: 48 }));
        assert_eq!(kb.release(KeyPos::Z), None);
    }

    #[test]
    fn octave_change_while_held_releases_the_original_note() {
        let mut kb = ComputerKeyboard::default();
        kb.press(KeyPos::Q);
        kb.octave_up();
        assert_eq!(kb.release(KeyPos::Q), Some(KeyAction::NoteOff { key: 60 }));
        assert_eq!(kb.note_for(KeyPos::Q), Some(72));
    }

    #[test]
    fn overlapping_rows_release_once() {
        let mut kb = ComputerKeyboard::default();
        // Comma (lower row) and Q (upper row) are both C4.
        assert!(kb.press(KeyPos::Comma).is_some());
        assert!(kb.press(KeyPos::Q).is_some());
        assert_eq!(kb.release(KeyPos::Comma), None, "still held by Q");
        assert_eq!(kb.release(KeyPos::Q), Some(KeyAction::NoteOff { key: 60 }));
    }

    #[test]
    fn octave_and_velocity_are_clamped() {
        let mut kb = ComputerKeyboard::default();
        for _ in 0..20 {
            kb.octave_up();
            kb.velocity_up();
        }
        assert_eq!(kb.octave(), ComputerKeyboard::MAX_OCTAVE);
        assert_eq!(kb.note_for(KeyPos::CloseBracket), Some(127));
        assert_eq!(kb.velocity(), 127);
        for _ in 0..20 {
            kb.octave_down();
            kb.velocity_down();
        }
        assert_eq!(kb.note_for(KeyPos::Z), Some(0));
        assert_eq!(kb.velocity(), 16);
    }
}
