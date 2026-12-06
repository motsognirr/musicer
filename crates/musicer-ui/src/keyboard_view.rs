//! The on-screen keyboard strip: shows which computer key plays which note.

use crate::app::MusicerApp;
use crate::theme;
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, pos2, vec2};
use musicer_midi::KeyPos;

impl MusicerApp {
    pub(crate) fn keyboard_strip(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("keyboard")
            .resizable(false)
            .exact_size(86.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(150.0);
                        let state = if self.play_mode {
                            "Play mode on"
                        } else {
                            "Play mode off"
                        };
                        ui.label(RichText::new(state).strong().color(if self.play_mode {
                            theme::ACCENT
                        } else {
                            theme::TEXT_DIM
                        }));
                        ui.label(
                            RichText::new(format!(
                                "Octave: {}",
                                musicer_midi::note_name(self.keyboard.base_note())
                            ))
                            .small(),
                        );
                        ui.label(
                            RichText::new(format!("Velocity: {}", self.keyboard.velocity()))
                                .small(),
                        );
                        ui.label(
                            RichText::new("← → octave · ↓ ↑ velocity")
                                .small()
                                .color(theme::TEXT_DIM),
                        );
                    });

                    // 31 semitones from the base C: Z row from 0, Q row from 12.
                    let base = self.keyboard.base_note();
                    let mut keys: [Vec<KeyPos>; 32] = Default::default();
                    for k in KeyPos::NOTE_KEYS {
                        if let Some(s) = k.semitone() {
                            keys[s as usize].push(k);
                        }
                    }
                    let whites: Vec<u8> = (0..32u8).filter(|s| !is_black(*s)).collect();
                    let white_w = 26.0;
                    let h = 72.0;
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(whites.len() as f32 * white_w, h),
                        Sense::click(),
                    );
                    let painter = ui.painter_at(rect);
                    let held: Vec<u8> = self.keyboard.held_notes().collect();
                    let mut black_rects = Vec::new();
                    let mut white_rects = Vec::new();
                    for (i, s) in whites.iter().enumerate() {
                        let r = Rect::from_min_size(
                            pos2(rect.left() + i as f32 * white_w, rect.top()),
                            vec2(white_w - 1.0, h),
                        );
                        white_rects.push((*s, r));
                        if *s % 12 != 4 && *s % 12 != 11 && *s < 31 {
                            let br = Rect::from_min_size(
                                pos2(r.right() - 8.0, rect.top()),
                                vec2(16.0, h * 0.58),
                            );
                            black_rects.push((*s + 1, br));
                        }
                    }
                    let label = |s: u8| {
                        keys.get(s as usize)
                            .map(|ks| ks.iter().map(|k| k.label()).collect::<Vec<_>>().join(" "))
                            .unwrap_or_default()
                    };
                    for (s, r) in &white_rects {
                        let note = base.saturating_add(*s);
                        let lit = held.contains(&note);
                        painter.rect_filled(
                            *r,
                            2.0,
                            if lit {
                                theme::ACCENT
                            } else {
                                Color32::from_gray(215)
                            },
                        );
                        painter.text(
                            r.center_bottom() - vec2(0.0, 14.0),
                            Align2::CENTER_CENTER,
                            label(*s),
                            FontId::monospace(11.0),
                            Color32::from_gray(30),
                        );
                        if *s % 12 == 0 {
                            painter.text(
                                r.center_bottom() - vec2(0.0, 3.0),
                                Align2::CENTER_BOTTOM,
                                musicer_midi::note_name(note),
                                FontId::proportional(9.0),
                                Color32::from_gray(90),
                            );
                        }
                    }
                    for (s, r) in &black_rects {
                        let note = base.saturating_add(*s);
                        let lit = held.contains(&note);
                        painter.rect_filled(
                            *r,
                            2.0,
                            if lit {
                                theme::ACCENT
                            } else {
                                Color32::from_gray(35)
                            },
                        );
                        painter.rect_stroke(
                            *r,
                            2.0,
                            Stroke::new(1.0, Color32::from_gray(10)),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            r.center_bottom() - vec2(0.0, 10.0),
                            Align2::CENTER_CENTER,
                            label(*s),
                            FontId::monospace(10.0),
                            Color32::from_gray(220),
                        );
                    }
                    if !self.play_mode {
                        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(120));
                    }
                    if resp.clicked()
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        let hit = black_rects
                            .iter()
                            .find(|(_, r)| r.contains(p))
                            .or_else(|| white_rects.iter().find(|(_, r)| r.contains(p)));
                        if let Some((s, _)) = hit {
                            self.audition(base.saturating_add(*s));
                        }
                    }
                    if resp.hovered() {
                        self.hint = Some(
                            "These keys play notes in play mode. Click a key to hear it.".into(),
                        );
                    }
                });
            });
    }
}

fn is_black(s: u8) -> bool {
    matches!(s % 12, 1 | 3 | 6 | 8 | 10)
}
