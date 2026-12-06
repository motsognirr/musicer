//! The note grid: a step-sequencer view of the selected track's clip.
//!
//! Click an empty cell to add a sixteenth note, drag sideways to draw a
//! longer one, click a note to remove it. The piano column auditions.

use crate::app::MusicerApp;
use crate::theme;
use egui::{Align2, Color32, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use musicer_engine_api::LiveEvent;
use musicer_model::{ClipContent, Command, Note, NoteId};
use musicer_time::MusicalTime;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const LOWEST: u8 = 24; // C1
const HIGHEST: u8 = 108; // C8
const ROW_H: f32 = 14.0;
const KEYS_W: f32 = 52.0;
const STEP: MusicalTime = MusicalTime::fraction(1, 4);
const AUDITION: Duration = Duration::from_millis(250);

fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

/// A note being drawn by dragging, in steps.
#[derive(Clone, Copy)]
struct Drawing {
    pitch: u8,
    from: i64,
    to: i64,
}

impl MusicerApp {
    pub(crate) fn audition(&mut self, key: u8) {
        let now = Instant::now();
        self.session.live(LiveEvent::NoteOn {
            key,
            velocity: self.keyboard.velocity() as f32 / 127.0,
            at: now,
        });
        self.audition_offs.retain(|(k, _)| *k != key);
        self.audition_offs.push((key, now + AUDITION));
    }

    pub(crate) fn note_grid(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        egui::CentralPanel::default().show(ui, |ui| {
            let Some(track) = self.selected_track.and_then(|t| doc.track(t).cloned()) else {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new("Add a track to start").color(theme::TEXT_DIM));
                });
                return;
            };
            let Some(inst) = track.clips.first().copied() else {
                ui.label(RichText::new("This track has no clip").color(theme::TEXT_DIM));
                return;
            };
            let Some(clip) = doc.clip(inst.clip).cloned() else {
                return;
            };
            let ClipContent::Notes(notes) = &clip.content;

            // Header: clip name and length.
            let sig = doc.time.signature.signature_at(MusicalTime::ZERO);
            let bar = sig.bar_length();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&clip.name)
                        .strong()
                        .color(theme::track_color(track.color)),
                );
                ui.separator();
                ui.label("Length");
                let bars_now = (clip.length.ticks() as f64 / bar.ticks() as f64).max(0.25);
                let mut bars = bars_now;
                let r = ui.add(
                    egui::DragValue::new(&mut bars)
                        .range(0.25..=64.0)
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(" bars"),
                );
                self.hint(&r, "Clip length in bars; the clip loops over this length");
                if r.changed() {
                    // Whole beats when dragging; quarter bars at most.
                    let beats = (bars * bar.as_beats_f64()).round().max(1.0) as i64;
                    let length = MusicalTime::beats(beats);
                    if length != clip.length {
                        self.session.edit(Command::SetClipLength {
                            clip: clip.id,
                            length,
                        });
                    }
                }
                ui.separator();
                ui.label(
                    RichText::new(
                        "Click: add / remove · Drag: draw a long note · Keys on the left audition",
                    )
                    .small()
                    .color(theme::TEXT_DIM),
                );
            });
            ui.add_space(4.0);

            let steps = ((clip.length.ticks() + STEP.ticks() - 1) / STEP.ticks()).max(1);
            let rows = (HIGHEST - LOWEST + 1) as usize;
            let avail_w = ui.available_width() - KEYS_W - 12.0;
            let step_w = (avail_w / steps as f32).clamp(6.0, 48.0);
            let total_h = rows as f32 * ROW_H;

            // Scroll to middle C on first show of each clip.
            let scroll_id = Id::unique(("grid-scrolled", clip.id));
            let first = !ui.data(|d| d.get_temp::<bool>(scroll_id).unwrap_or(false));
            let mut area = egui::ScrollArea::both()
                .id_salt("grid")
                .auto_shrink([false, false]);
            if first {
                ui.data_mut(|d| d.insert_temp(scroll_id, true));
                let c5_row = (HIGHEST - 72) as f32;
                area = area.vertical_scroll_offset((c5_row * ROW_H - 120.0).max(0.0));
            }
            let status = self.session.status();
            let playing = status.playing.load(Ordering::Relaxed);
            let position = MusicalTime(status.position_ticks.load(Ordering::Relaxed));
            let held: Vec<u8> = self
                .keyboard
                .held_notes()
                .chain(self.audition_offs.iter().map(|a| a.0))
                .collect();

            area.show(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(
                    vec2(KEYS_W + steps as f32 * step_w, total_h),
                    Sense::hover(),
                );
                let keys_rect = Rect::from_min_size(rect.min, vec2(KEYS_W, total_h));
                let grid_rect =
                    Rect::from_min_max(pos2(rect.left() + KEYS_W, rect.top()), rect.max);
                let painter = ui.painter_at(rect);
                let row_y = |pitch: u8| rect.top() + (HIGHEST - pitch) as f32 * ROW_H;
                let step_x = |t: MusicalTime| {
                    grid_rect.left() + (t.ticks() as f64 / STEP.ticks() as f64) as f32 * step_w
                };
                let pitch_at = |p: Pos2| -> Option<u8> {
                    let row = ((p.y - rect.top()) / ROW_H).floor() as i32;
                    (0..rows as i32).contains(&row).then(|| HIGHEST - row as u8)
                };
                let clip_rect = ui.clip_rect();

                // Background rows.
                for pitch in LOWEST..=HIGHEST {
                    let y = row_y(pitch);
                    if y > clip_rect.bottom() || y + ROW_H < clip_rect.top() {
                        continue;
                    }
                    let row = Rect::from_min_size(
                        pos2(grid_rect.left(), y),
                        vec2(grid_rect.width(), ROW_H),
                    );
                    painter.rect_filled(
                        row,
                        0.0,
                        if is_black(pitch) {
                            theme::GRID_BLACK_ROW
                        } else {
                            theme::GRID_BG
                        },
                    );
                    if pitch % 12 == 0 {
                        painter.line_segment(
                            [row.left_bottom(), row.right_bottom()],
                            Stroke::new(1.0, theme::GRID_BEAT),
                        );
                    }
                }
                // Vertical lines: steps, beats, bars.
                for s in 0..=steps {
                    let t = MusicalTime(s * STEP.ticks());
                    let x = step_x(t);
                    let color = if t.ticks() % bar.ticks() == 0 {
                        theme::GRID_BAR
                    } else if t.ticks() % sig.beat_length().ticks() == 0 {
                        theme::GRID_BEAT
                    } else {
                        theme::GRID_LINE
                    };
                    painter.line_segment(
                        [pos2(x, grid_rect.top()), pos2(x, grid_rect.bottom())],
                        Stroke::new(1.0, color),
                    );
                }

                // Notes.
                let color = theme::track_color(track.color);
                for n in notes {
                    if n.pitch < LOWEST || n.pitch > HIGHEST {
                        continue;
                    }
                    let y = row_y(n.pitch);
                    let x0 = step_x(n.start);
                    let x1 = step_x(n.end().min(clip.length)).max(x0 + 3.0);
                    let r = Rect::from_min_max(
                        pos2(x0 + 1.0, y + 1.0),
                        pos2(x1 - 1.0, y + ROW_H - 1.0),
                    );
                    let fill = if n.muted {
                        Color32::from_gray(90)
                    } else {
                        color.gamma_multiply(0.45 + 0.55 * n.velocity)
                    };
                    painter.rect_filled(r, 2.0, fill);
                    painter.rect_stroke(r, 2.0, Stroke::new(1.0, color), egui::StrokeKind::Inside);
                }

                // Drawing in progress.
                let draw_id = Id::unique("grid-drawing");
                let grid_resp =
                    ui.interact(grid_rect, Id::unique("grid-cells"), Sense::click_and_drag());
                let drawing: Option<Drawing> = ui.data(|d| d.get_temp(draw_id));
                if let Some(d) = drawing {
                    let (a, b) = (d.from.min(d.to), d.from.max(d.to));
                    let r = Rect::from_min_max(
                        pos2(
                            step_x(MusicalTime(a * STEP.ticks())) + 1.0,
                            row_y(d.pitch) + 1.0,
                        ),
                        pos2(
                            step_x(MusicalTime((b + 1) * STEP.ticks())) - 1.0,
                            row_y(d.pitch) + ROW_H - 1.0,
                        ),
                    );
                    painter.rect_filled(r, 2.0, color.gamma_multiply(0.6));
                }

                // Playhead.
                if playing
                    && clip.length > MusicalTime::ZERO
                    && position >= inst.start
                    && position < inst.start + inst.length
                {
                    let rel = position - inst.start + inst.offset;
                    let rel = if inst.looped {
                        rel.wrap(clip.length)
                    } else {
                        rel
                    };
                    let x = step_x(rel);
                    painter.line_segment(
                        [pos2(x, grid_rect.top()), pos2(x, grid_rect.bottom())],
                        Stroke::new(1.5, theme::PLAY),
                    );
                }

                // Piano column.
                let keys_resp = ui.interact(keys_rect, Id::unique("grid-keys"), Sense::click());
                for pitch in LOWEST..=HIGHEST {
                    let y = row_y(pitch);
                    if y > clip_rect.bottom() || y + ROW_H < clip_rect.top() {
                        continue;
                    }
                    let r =
                        Rect::from_min_size(pos2(keys_rect.left(), y), vec2(KEYS_W - 2.0, ROW_H));
                    let lit = held.contains(&pitch);
                    let fill = match (lit, is_black(pitch)) {
                        (true, _) => theme::ACCENT,
                        (false, true) => Color32::from_gray(40),
                        (false, false) => Color32::from_gray(200),
                    };
                    painter.rect_filled(r.shrink2(vec2(0.0, 0.5)), 1.0, fill);
                    if pitch % 12 == 0 {
                        painter.text(
                            r.right_center() - vec2(3.0, 0.0),
                            Align2::RIGHT_CENTER,
                            musicer_midi::note_name(pitch),
                            FontId::proportional(10.0),
                            Color32::from_gray(40),
                        );
                    }
                }
                if keys_resp.clicked()
                    && let Some(p) = keys_resp.interact_pointer_pos().and_then(pitch_at)
                {
                    self.audition(p);
                }
                if keys_resp.hovered() {
                    self.hint = Some("Click a key to hear it".into());
                }

                // Grid interaction.
                let cell_at = |p: Pos2| -> Option<(u8, i64)> {
                    let pitch = pitch_at(p)?;
                    let s = ((p.x - grid_rect.left()) / step_w).floor() as i64;
                    (0..steps).contains(&s).then_some((pitch, s))
                };
                let hit = |p: Pos2| -> Option<NoteId> {
                    let pitch = pitch_at(p)?;
                    let t = MusicalTime(
                        (((p.x - grid_rect.left()) / step_w) as f64 * STEP.ticks() as f64) as i64,
                    );
                    notes
                        .iter()
                        .find(|n| n.pitch == pitch && n.start <= t && t < n.end())
                        .map(|n| n.id)
                };
                if let Some(p) = grid_resp.hover_pos()
                    && let Some((pitch, s)) = cell_at(p)
                {
                    let bbt = doc
                        .time
                        .signature
                        .bar_beat_tick(MusicalTime(s * STEP.ticks()));
                    self.hint = Some(if hit(p).is_some() {
                        format!(
                            "{} at {bbt}: click to remove",
                            musicer_midi::note_name(pitch)
                        )
                    } else {
                        format!(
                            "{} at {bbt}: click to add, drag to draw a longer note",
                            musicer_midi::note_name(pitch)
                        )
                    });
                }
                let velocity = self.keyboard.velocity() as f32 / 127.0;
                let pointer = grid_resp.interact_pointer_pos();
                if grid_resp.clicked() {
                    if let Some(p) = pointer {
                        if let Some(id) = hit(p) {
                            self.session.edit(Command::RemoveNotes {
                                clip: clip.id,
                                notes: vec![id],
                            });
                        } else if let Some((pitch, s)) = cell_at(p) {
                            let note = Note {
                                id: NoteId::new(),
                                start: MusicalTime(s * STEP.ticks()),
                                length: STEP,
                                pitch,
                                velocity,
                                muted: false,
                            };
                            self.session.edit(Command::AddNote {
                                clip: clip.id,
                                note,
                            });
                            self.audition(pitch);
                        }
                    }
                } else if grid_resp.drag_started() {
                    if let Some((pitch, s)) =
                        pointer.and_then(|p| if hit(p).is_none() { cell_at(p) } else { None })
                    {
                        ui.data_mut(|d| {
                            d.insert_temp(
                                draw_id,
                                Drawing {
                                    pitch,
                                    from: s,
                                    to: s,
                                },
                            )
                        });
                        self.audition(pitch);
                    }
                } else if grid_resp.dragged() {
                    if let (Some(mut d), Some(p)) = (drawing, pointer) {
                        d.to = (((p.x - grid_rect.left()) / step_w).floor() as i64)
                            .clamp(0, steps - 1);
                        ui.data_mut(|data| data.insert_temp(draw_id, d));
                    }
                } else if grid_resp.drag_stopped()
                    && let Some(d) = drawing
                {
                    ui.data_mut(|data| data.remove::<Drawing>(draw_id));
                    let (a, b) = (d.from.min(d.to), d.from.max(d.to));
                    let note = Note {
                        id: NoteId::new(),
                        start: MusicalTime(a * STEP.ticks()),
                        length: MusicalTime((b - a + 1) * STEP.ticks()),
                        pitch: d.pitch,
                        velocity,
                        muted: false,
                    };
                    self.session.edit(Command::AddNote {
                        clip: clip.id,
                        note,
                    });
                }
            });
        });
    }
}
