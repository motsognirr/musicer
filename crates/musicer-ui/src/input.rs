//! Keyboard handling: play mode and shortcuts (spec §6.6, §6.6.1).
//!
//! Runs at the start of each shown frame, before any widget sees its input. Keys the
//! instrument uses are removed from egui's event list, so a note key never
//! also activates a focused button.

use crate::app::{Dialog, MusicerApp};
use egui::{Event, Key, Modifiers};
use musicer_engine_api::LiveEvent;
use musicer_midi::{KeyAction, KeyPos};
use musicer_model::Command;
use musicer_session::SessionCmd;
use std::time::Instant;

/// Maps an egui physical key to the note-map position, if it has one.
#[rustfmt::skip]
pub fn key_pos(key: Key) -> Option<KeyPos> {
    use KeyPos as P;
    Some(match key {
        Key::Q => P::Q, Key::W => P::W, Key::E => P::E, Key::R => P::R, Key::T => P::T,
        Key::Y => P::Y, Key::U => P::U, Key::I => P::I, Key::O => P::O, Key::P => P::P,
        Key::OpenBracket => P::OpenBracket, Key::CloseBracket => P::CloseBracket,
        Key::Num2 => P::Num2, Key::Num3 => P::Num3, Key::Num5 => P::Num5, Key::Num6 => P::Num6,
        Key::Num7 => P::Num7, Key::Num9 => P::Num9, Key::Num0 => P::Num0, Key::Equals => P::Equals,
        Key::Z => P::Z, Key::X => P::X, Key::C => P::C, Key::V => P::V, Key::B => P::B,
        Key::N => P::N, Key::M => P::M, Key::Comma => P::Comma, Key::Period => P::Period,
        Key::Slash => P::Slash, Key::S => P::S, Key::D => P::D, Key::G => P::G, Key::H => P::H,
        Key::J => P::J, Key::L => P::L, Key::Semicolon => P::Semicolon,
        Key::Num1 => P::Num1, Key::Num4 => P::Num4, Key::Num8 => P::Num8, Key::Minus => P::Minus,
        Key::A => P::A, Key::F => P::F, Key::K => P::K, Key::Quote => P::Quote,
        _ => return None,
    })
}

fn plain(m: &Modifiers) -> bool {
    !m.ctrl && !m.alt && !m.command && !m.mac_cmd
}

fn only_alt(m: &Modifiers) -> bool {
    m.alt && !m.ctrl && !m.command && !m.mac_cmd
}

impl MusicerApp {
    pub(crate) fn handle_input(&mut self, ctx: &egui::Context) {
        let text_focus = ctx.egui_wants_keyboard_input();
        if text_focus && !self.text_focus_before {
            // Typing starts: release everything the keyboard was holding.
            self.release_all_live();
        }
        self.text_focus_before = text_focus;

        let (events, modifiers) = ctx.input(|i| (i.events.clone(), i.modifiers));
        let mut consumed = vec![false; events.len()];

        // Sustain follows the Shift key in play mode.
        let sustain = self.play_mode && !text_focus && modifiers.shift && self.dialog.is_none();
        if sustain != self.sustain {
            self.sustain = sustain;
            self.session.live(LiveEvent::Sustain {
                on: sustain,
                at: Instant::now(),
            });
        }

        for (idx, ev) in events.iter().enumerate() {
            match ev {
                Event::WindowFocused(false) => self.release_all_live(),
                Event::Text(_) if self.play_mode && !text_focus => consumed[idx] = true,
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers: m,
                    ..
                } => {
                    if text_focus || self.dialog.is_some() {
                        continue;
                    }
                    let phys = physical_key.unwrap_or(*key);
                    consumed[idx] = self.handle_key(*key, phys, *pressed, *repeat, m);
                }
                _ => {}
            }
        }
        ctx.input_mut(|i| {
            let mut k = 0;
            i.events.retain(|_| {
                let keep = !consumed.get(k).copied().unwrap_or(false);
                k += 1;
                keep
            });
        });
    }

    /// Returns true if the key was used.
    fn handle_key(
        &mut self,
        key: Key,
        phys: Key,
        pressed: bool,
        repeat: bool,
        m: &Modifiers,
    ) -> bool {
        // Commands with Ctrl work in every mode. They use the logical key so
        // Ctrl+Z is Z on every layout.
        if pressed && m.command {
            let shift = m.shift;
            match key {
                Key::Z if shift => self.session.send(SessionCmd::Redo),
                Key::Z => self.session.send(SessionCmd::Undo),
                Key::Y => self.session.send(SessionCmd::Redo),
                Key::S if shift => self.open_save_as(),
                Key::S => self.save(),
                Key::O => self.request_dialog(Dialog::open_default()),
                Key::N => self.request_new(),
                Key::K if shift => self.show_keyboard = !self.show_keyboard,
                Key::D if !shift => match self.selected_cell {
                    Some(cell) => self.duplicate_clip(cell),
                    None => return false,
                },
                _ => return false,
            }
            return true;
        }
        if pressed && !repeat && phys == Key::Backtick && plain(m) {
            self.set_play_mode(!self.play_mode);
            return true;
        }
        if pressed && phys == Key::Space && plain(m) {
            if !repeat {
                if m.shift {
                    self.session
                        .send(SessionCmd::Locate(musicer_time::MusicalTime::ZERO));
                    self.session.send(SessionCmd::Play);
                } else {
                    self.session.send(SessionCmd::TogglePlay);
                }
            }
            return true;
        }
        if pressed && phys == Key::Home && plain(m) {
            self.session
                .send(SessionCmd::Locate(musicer_time::MusicalTime::ZERO));
            return true;
        }
        // The selected grid clip. These keys never play notes.
        if pressed && !repeat && plain(m) && !m.shift {
            let doc = self.session.doc();
            let cell = self
                .selected_cell
                .filter(|c| doc.slot(c.track, c.scene).is_some());
            match (phys, cell) {
                (Key::Enter, Some(c)) => {
                    self.session.send(SessionCmd::LaunchSlot {
                        track: c.track,
                        scene: c.scene,
                    });
                    return true;
                }
                (Key::Delete | Key::Backspace, Some(c)) => {
                    self.delete_clip(c);
                    return true;
                }
                _ => {}
            }
        }

        if self.play_mode && plain(m) {
            if let Some(pos) = key_pos(phys) {
                let action = if pressed {
                    if repeat {
                        None
                    } else {
                        self.keyboard.press(pos)
                    }
                } else {
                    self.keyboard.release(pos)
                };
                match action {
                    Some(KeyAction::NoteOn { key, velocity }) => {
                        self.session.live(LiveEvent::NoteOn {
                            key,
                            velocity,
                            at: Instant::now(),
                        })
                    }
                    Some(KeyAction::NoteOff { key }) => self.session.live(LiveEvent::NoteOff {
                        key,
                        at: Instant::now(),
                    }),
                    None => {}
                }
                return true;
            }
            if pressed && !repeat {
                match phys {
                    Key::ArrowLeft => self.keyboard.octave_down(),
                    Key::ArrowRight => self.keyboard.octave_up(),
                    Key::ArrowDown => self.keyboard.velocity_down(),
                    Key::ArrowUp => self.keyboard.velocity_up(),
                    _ => return false,
                }
                return true;
            }
            return matches!(
                phys,
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowDown | Key::ArrowUp
            );
        }

        // Single-key shortcuts: plain outside play mode, with Alt inside it.
        let single = if self.play_mode {
            only_alt(m)
        } else {
            plain(m) && !m.shift
        };
        if pressed && !repeat && single {
            let doc = self.session.doc();
            let selected = self.selected_track.and_then(|t| doc.track(t).cloned());
            match phys {
                Key::L => {
                    let mut region = doc.loop_region;
                    region.enabled = !region.enabled;
                    self.session.edit(Command::SetLoop { region });
                }
                Key::M => {
                    let on = !self.session.metronome();
                    self.session.send(SessionCmd::SetMetronome(on));
                }
                Key::Num0 => {
                    if let Some(t) = selected {
                        self.session.edit(Command::SetTrackMute {
                            track: t.id,
                            mute: !t.mixer.mute,
                        });
                    }
                }
                Key::S => {
                    if let Some(t) = selected {
                        self.session.edit(Command::SetTrackSolo {
                            track: t.id,
                            solo: !t.mixer.solo,
                        });
                    }
                }
                _ => return false,
            }
            return true;
        }
        false
    }

    pub(crate) fn set_play_mode(&mut self, on: bool) {
        if !on {
            self.release_all_live();
        }
        self.play_mode = on;
    }

    /// Releases every note the keyboard holds (focus loss, typing, leaving play mode).
    pub(crate) fn release_all_live(&mut self) {
        self.keyboard.release_all();
        self.sustain = false;
        self.session.live(LiveEvent::AllNotesOff);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_note_key_has_an_egui_key() {
        for pos in KeyPos::NOTE_KEYS {
            assert!(
                Key::ALL.iter().any(|k| key_pos(*k) == Some(pos)),
                "{pos:?} is unreachable"
            );
        }
    }

    #[test]
    fn transport_keys_are_not_notes() {
        // Space, Home and the backtick must never map to notes.
        for k in [
            Key::Space,
            Key::Home,
            Key::Backtick,
            Key::ArrowLeft,
            Key::ArrowUp,
        ] {
            assert_eq!(key_pos(k), None);
        }
    }
}
