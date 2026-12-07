//! The sketch grid (spec §6.2.1): tracks are columns, scenes are rows.
//!
//! Click a clip's ▶ to launch it, its body to select it (the editor below
//! follows), and drag it to move it (with Ctrl or Alt: copy). Double-click
//! an empty cell to create a clip. The column on the right launches scenes.

use crate::app::{Dialog, MusicerApp, Rename};
use crate::theme;
use egui::{Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, pos2, vec2};
use musicer_engine_api::LaunchStatus;
use musicer_model::template::empty_clip;
use musicer_model::{Command, Document, Scene, SceneId, SlotClip, TrackId};
use musicer_session::SessionCmd;
use musicer_time::MusicalTime;
use std::sync::Arc;
use std::sync::atomic::Ordering;

const COL_W: f32 = 132.0;
const ROW_H: f32 = 26.0;
const HEAD_H: f32 = 24.0;
const FOOT_H: f32 = 26.0;
const SCENE_W: f32 = 116.0;
const LAUNCH_W: f32 = 22.0;
const GAP: f32 = 2.0;

/// A clip being dragged to another cell.
#[derive(Clone, Copy)]
struct Dragging {
    track: TrackId,
    scene: SceneId,
}

/// A grid cell.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Cell {
    pub track: TrackId,
    pub scene: SceneId,
}

/// How a cell's clip is doing in the engine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ClipState {
    Idle,
    /// Playing, or cued while the transport is stopped.
    Playing,
    /// Waiting for its launch point.
    Queued,
}

fn scene_label(doc: &Document, index: usize) -> String {
    let name = &doc.scenes[index].name;
    if name.is_empty() {
        format!("{}", index + 1)
    } else {
        name.clone()
    }
}

/// The default length of a new clip: one bar.
pub(crate) fn new_clip_length(doc: &Document) -> MusicalTime {
    doc.time
        .signature
        .signature_at(MusicalTime::ZERO)
        .bar_length()
}

impl MusicerApp {
    pub(crate) fn launch_status(&self, track: TrackId) -> Option<Arc<LaunchStatus>> {
        self.session.meters().launch.get(&track).cloned()
    }

    /// Creates an empty clip in a cell and selects it.
    pub(crate) fn create_clip(&mut self, cell: Cell) {
        let doc = self.session.doc();
        let Some(track) = doc.track(cell.track) else {
            return;
        };
        let clip = empty_clip(&track.name, new_clip_length(&doc));
        self.session.edit(Command::SetSlot {
            track: cell.track,
            scene: cell.scene,
            slot: Some(SlotClip::new(clip.id)),
            clip: Some(clip),
        });
        self.select_cell(cell);
    }

    pub(crate) fn select_cell(&mut self, cell: Cell) {
        let doc = self.session.doc();
        self.cell_pending =
            doc.track(cell.track).is_none() || doc.scene_index(cell.scene).is_none();
        self.selected_cell = Some(cell);
        self.selected_track = Some(cell.track);
        self.show_master = false;
    }

    /// Copies a cell's clip into the next empty cell below it, or into a
    /// new scene under the last one.
    pub(crate) fn duplicate_clip(&mut self, cell: Cell) {
        let doc = self.session.doc();
        let (Some(track), Some(from)) = (doc.track(cell.track), doc.scene_index(cell.scene)) else {
            return;
        };
        let Some(slot) = track.slots[from] else {
            return;
        };
        let Some(content) = doc.clip(slot.clip) else {
            return;
        };
        let copy = content.duplicate();
        let new_slot = SlotClip {
            launch: slot.launch,
            ..SlotClip::new(copy.id)
        };
        let target = (from + 1..doc.scenes.len()).find(|i| track.slots[*i].is_none());
        let label = Some("Duplicate clip".to_owned());
        let to = match target {
            Some(i) => {
                let scene = doc.scenes[i].id;
                self.session.edit_gesture(
                    Command::SetSlot {
                        track: cell.track,
                        scene,
                        slot: Some(new_slot),
                        clip: Some(copy),
                    },
                    None,
                    label,
                );
                scene
            }
            None => {
                let scene = Scene::new("");
                let id = scene.id;
                self.session.edit_gesture(
                    Command::AddScene {
                        scene,
                        index: doc.scenes.len(),
                        slots: vec![(cell.track, new_slot)],
                        clips: vec![copy],
                    },
                    None,
                    label,
                );
                id
            }
        };
        self.select_cell(Cell {
            track: cell.track,
            scene: to,
        });
    }

    pub(crate) fn delete_clip(&mut self, cell: Cell) {
        if self.selected_cell == Some(cell) {
            self.selected_cell = None;
        }
        self.session.edit(Command::SetSlot {
            track: cell.track,
            scene: cell.scene,
            slot: None,
            clip: None,
        });
    }

    /// Inserts a copy of a scene's row below it.
    fn duplicate_scene(&mut self, doc: &Document, index: usize) {
        let mut slots = Vec::new();
        let mut clips = Vec::new();
        for t in &doc.tracks {
            if let Some(s) = t.slots[index]
                && let Some(c) = doc.clip(s.clip)
            {
                let copy = c.duplicate();
                slots.push((
                    t.id,
                    SlotClip {
                        launch: s.launch,
                        ..SlotClip::new(copy.id)
                    },
                ));
                clips.push(copy);
            }
        }
        self.session.edit_gesture(
            Command::AddScene {
                scene: Scene::new(doc.scenes[index].name.clone()),
                index: index + 1,
                slots,
                clips,
            },
            None,
            Some("Duplicate scene".into()),
        );
    }

    pub(crate) fn sketch_grid(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        let meters = self.session.meters();
        let transport = self.session.status().playing.load(Ordering::Relaxed);
        egui::Panel::top("sketch")
            .resizable(true)
            .default_size(272.0)
            .min_size(110.0)
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt("sketch-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.grid_contents(ui, &doc, &meters, transport));
            });
    }

    fn grid_contents(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Arc<Document>,
        meters: &musicer_session::Meters,
        transport: bool,
    ) {
        let cols = doc.tracks.len();
        let rows = doc.scenes.len();
        let width = cols as f32 * COL_W + SCENE_W + 8.0;
        let height = HEAD_H + rows as f32 * ROW_H + FOOT_H + 4.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let painter = ui.painter_at(rect);
        let origin = rect.min;
        let col_x = |c: usize| origin.x + c as f32 * COL_W;
        let row_y = |r: usize| origin.y + HEAD_H + r as f32 * ROW_H;
        let scene_x = col_x(cols) + 6.0;
        let cell_rect = |c: usize, r: usize| {
            Rect::from_min_size(pos2(col_x(c), row_y(r)), vec2(COL_W - GAP, ROW_H - GAP))
        };
        let cell_at = |p: Pos2| -> Option<(usize, usize)> {
            let c = ((p.x - origin.x) / COL_W).floor();
            let r = ((p.y - origin.y - HEAD_H) / ROW_H).floor();
            (c >= 0.0 && r >= 0.0 && (c as usize) < cols && (r as usize) < rows)
                .then_some((c as usize, r as usize))
        };
        let blink = (ui.input(|i| i.time) * 3.0) as i64 % 2 == 0;
        let mut any_queued = false;
        let drag_id = Id::unique("sketch-drag");
        let dragging: Option<Dragging> = ui.data(|d| d.get_temp(drag_id));

        // Track headers.
        for (c, track) in doc.tracks.iter().enumerate() {
            let r = Rect::from_min_size(pos2(col_x(c), origin.y), vec2(COL_W - GAP, HEAD_H - GAP));
            let color = theme::track_color(track.color);
            let selected = self.selected_track == Some(track.id) && !self.show_master;
            painter.rect_filled(
                r,
                3.0,
                if selected {
                    Color32::from_rgb(0x33, 0x37, 0x3F)
                } else {
                    Color32::from_rgb(0x2A, 0x2D, 0x33)
                },
            );
            painter.rect_filled(
                Rect::from_min_size(r.min, vec2(COL_W - GAP, 3.0)),
                1.0,
                color,
            );
            painter.text(
                r.left_center() + vec2(6.0, 1.0),
                Align2::LEFT_CENTER,
                &track.name,
                FontId::proportional(13.0),
                if selected {
                    Color32::WHITE
                } else {
                    theme::TEXT
                },
            );
            let resp = ui.interact(r, Id::unique(("sketch-head", track.id)), Sense::click());
            if resp.clicked() {
                self.selected_track = Some(track.id);
                self.show_master = false;
            }
            self.hint(&resp, "Select the track (its devices show below)");
        }

        // Cells.
        let mut drop_target = None;
        for (c, track) in doc.tracks.iter().enumerate() {
            let color = theme::track_color(track.color);
            let status = meters.launch.get(&track.id);
            let playing_id = status.and_then(|s| s.playing());
            let queued_id = status.and_then(|s| s.queued());
            let position = status.map_or(0, |s| s.position_ticks.load(Ordering::Relaxed));
            any_queued |= queued_id.is_some();
            for (r, scene) in doc.scenes.iter().enumerate() {
                let rect = cell_rect(c, r);
                let cell = Cell {
                    track: track.id,
                    scene: scene.id,
                };
                let selected = self.selected_cell == Some(cell);
                let Some(slot) = track.slots[r] else {
                    painter.rect_filled(rect, 3.0, theme::GRID_BG);
                    let resp = ui.interact(rect, Id::unique(("sketch-cell", cell)), Sense::click());
                    if resp.hovered() {
                        painter.rect_stroke(
                            rect,
                            3.0,
                            Stroke::new(1.0, theme::GRID_BAR),
                            egui::StrokeKind::Inside,
                        );
                        self.hint = Some("Double-click to create a clip".into());
                    }
                    if resp.double_clicked() {
                        self.create_clip(cell);
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Create clip").clicked() {
                            self.create_clip(cell);
                        }
                    });
                    continue;
                };
                let clip = doc.clip(slot.clip);
                let state = if queued_id == Some(slot.id.0) {
                    ClipState::Queued
                } else if playing_id == Some(slot.id.0) {
                    ClipState::Playing
                } else {
                    ClipState::Idle
                };
                let active = state == ClipState::Playing && transport;
                painter.rect_filled(
                    rect,
                    3.0,
                    if active {
                        color.gamma_multiply(0.85)
                    } else {
                        color.gamma_multiply(0.45)
                    },
                );
                if selected {
                    painter.rect_stroke(
                        rect,
                        3.0,
                        Stroke::new(1.5, Color32::WHITE),
                        egui::StrokeKind::Inside,
                    );
                }
                // Launch button.
                let launch_rect = Rect::from_min_size(rect.min, vec2(LAUNCH_W, rect.height()));
                let tri = launch_rect.shrink2(vec2(7.0, 7.0));
                let tri_color = match state {
                    ClipState::Playing if transport => theme::PLAY,
                    ClipState::Queued if blink => theme::PLAY,
                    _ => Color32::from_gray(230),
                };
                let points = vec![tri.left_top(), tri.left_bottom(), tri.right_center()];
                if state == ClipState::Playing && !transport {
                    // Cued: an outline, filled once playback starts.
                    painter.add(egui::Shape::closed_line(
                        points,
                        Stroke::new(1.5, theme::PLAY),
                    ));
                } else {
                    painter.add(egui::Shape::convex_polygon(points, tri_color, Stroke::NONE));
                }
                // Name and progress.
                if let Some(clip) = clip {
                    let name = if clip.name.is_empty() {
                        "Clip"
                    } else {
                        &clip.name
                    };
                    let text_rect = Rect::from_min_max(
                        pos2(launch_rect.right(), rect.top()),
                        pos2(rect.right() - 4.0, rect.bottom()),
                    );
                    painter.with_clip_rect(text_rect).text(
                        text_rect.left_center(),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(12.0),
                        Color32::WHITE,
                    );
                    if active && clip.length.0 > 0 {
                        let frac = (position as f64 / clip.length.0 as f64).clamp(0.0, 1.0) as f32;
                        let bar = Rect::from_min_size(
                            pos2(rect.left() + 2.0, rect.bottom() - 3.0),
                            vec2((rect.width() - 4.0) * frac, 2.0),
                        );
                        painter.rect_filled(bar, 1.0, Color32::WHITE);
                    }
                }

                let launch = ui.interact(
                    launch_rect,
                    Id::unique(("sketch-launch", cell)),
                    Sense::click(),
                );
                if launch.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                self.hint(
                    &launch,
                    "Launch the clip (Enter launches the selected clip)",
                );
                if launch.clicked() {
                    self.session.send(SessionCmd::LaunchSlot {
                        track: track.id,
                        scene: scene.id,
                    });
                }
                let body_rect = Rect::from_min_max(pos2(launch_rect.right(), rect.top()), rect.max);
                let body = ui.interact(
                    body_rect,
                    Id::unique(("sketch-body", cell)),
                    Sense::click_and_drag(),
                );
                self.hint(
                    &body,
                    "Click: select · Drag: move (Ctrl or Alt: copy) · Right-click: more",
                );
                if body.clicked() || body.drag_started() {
                    self.select_cell(cell);
                }
                if body.drag_started() {
                    ui.data_mut(|d| {
                        d.insert_temp(
                            drag_id,
                            Dragging {
                                track: track.id,
                                scene: scene.id,
                            },
                        )
                    });
                }
                if body.dragged() {
                    drop_target = body.interact_pointer_pos().and_then(cell_at);
                }
                if body.drag_stopped() {
                    ui.data_mut(|d| d.remove::<Dragging>(drag_id));
                    let copy = ui.input(|i| i.modifiers.alt || i.modifiers.command);
                    if let Some((tc, tr)) = body.interact_pointer_pos().and_then(cell_at) {
                        let to = Cell {
                            track: doc.tracks[tc].id,
                            scene: doc.scenes[tr].id,
                        };
                        self.drop_clip(doc, cell, to, copy);
                    }
                }
                body.context_menu(|ui| {
                    if ui.button("Launch").clicked() {
                        self.session.send(SessionCmd::LaunchSlot {
                            track: track.id,
                            scene: scene.id,
                        });
                    }
                    if ui
                        .add(egui::Button::new("Duplicate").shortcut_text("Ctrl+D"))
                        .clicked()
                    {
                        self.duplicate_clip(cell);
                    }
                    if ui.button("Rename…").clicked()
                        && let Some(clip) = clip
                    {
                        self.dialog = Some(Dialog::Rename {
                            what: Rename::Clip(clip.id),
                            name: clip.name.clone(),
                        });
                    }
                    if ui
                        .add(egui::Button::new("Delete").shortcut_text("Delete"))
                        .clicked()
                    {
                        self.delete_clip(cell);
                    }
                });
            }
        }

        // Where a dragged clip would land.
        if let (Some(d), Some((tc, tr))) = (dragging, drop_target) {
            let r = cell_rect(tc, tr);
            let same = doc.tracks[tc].id == d.track && doc.scenes[tr].id == d.scene;
            if !same {
                painter.rect_stroke(
                    r,
                    3.0,
                    Stroke::new(2.0, theme::ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
        }

        // Scene launchers.
        for (r, scene) in doc.scenes.iter().enumerate() {
            let rect =
                Rect::from_min_size(pos2(scene_x, row_y(r)), vec2(SCENE_W - GAP, ROW_H - GAP));
            let resp = ui.interact(rect, Id::unique(("sketch-scene", scene.id)), Sense::click());
            let fill = if resp.hovered() {
                Color32::from_rgb(0x3A, 0x3E, 0x46)
            } else {
                Color32::from_rgb(0x2E, 0x31, 0x37)
            };
            painter.rect_filled(rect, 3.0, fill);
            let tri = Rect::from_min_size(rect.min, vec2(LAUNCH_W, rect.height()))
                .shrink2(vec2(7.0, 7.0));
            painter.add(egui::Shape::convex_polygon(
                vec![tri.left_top(), tri.left_bottom(), tri.right_center()],
                Color32::from_gray(200),
                Stroke::NONE,
            ));
            painter.text(
                pos2(rect.left() + LAUNCH_W, rect.center().y),
                Align2::LEFT_CENTER,
                scene_label(doc, r),
                FontId::proportional(12.0),
                theme::TEXT,
            );
            self.hint(
                &resp,
                "▶ launches the scene: every track plays its clip in this row. \
                 Double-click the name to rename it",
            );
            // Only ▶ launches, so a double-click to rename can't launch the
            // scene and stop tracks, as for clips.
            let on_launch = resp
                .interact_pointer_pos()
                .is_some_and(|p| p.x < rect.left() + LAUNCH_W);
            if resp.clicked() && on_launch {
                self.session.send(SessionCmd::LaunchScene(scene.id));
            }
            if resp.double_clicked() && !on_launch {
                self.dialog = Some(Dialog::Rename {
                    what: Rename::Scene(scene.id),
                    name: scene.name.clone(),
                });
            }
            resp.context_menu(|ui| {
                if ui.button("Launch").clicked() {
                    self.session.send(SessionCmd::LaunchScene(scene.id));
                }
                if ui.button("Rename…").clicked() {
                    self.dialog = Some(Dialog::Rename {
                        what: Rename::Scene(scene.id),
                        name: scene.name.clone(),
                    });
                }
                if ui.button("Insert scene below").clicked() {
                    self.session.edit(Command::AddScene {
                        scene: Scene::new(""),
                        index: r + 1,
                        slots: vec![],
                        clips: vec![],
                    });
                }
                if ui.button("Duplicate scene").clicked() {
                    self.duplicate_scene(doc, r);
                }
                if ui
                    .add_enabled(doc.scenes.len() > 1, egui::Button::new("Delete scene"))
                    .clicked()
                {
                    self.session.edit(Command::RemoveScene { scene: scene.id });
                }
            });
        }

        // Footer: stop buttons, stop all, add scene.
        let foot_y = row_y(rows) + 2.0;
        for (c, track) in doc.tracks.iter().enumerate() {
            let r = Rect::from_min_size(pos2(col_x(c), foot_y), vec2(COL_W - GAP, FOOT_H - 4.0));
            let playing = meters
                .launch
                .get(&track.id)
                .is_some_and(|s| s.playing().is_some());
            let resp = ui.interact(r, Id::unique(("sketch-stop", track.id)), Sense::click());
            let fill = if resp.hovered() {
                Color32::from_rgb(0x3A, 0x3E, 0x46)
            } else {
                Color32::from_rgb(0x2A, 0x2D, 0x33)
            };
            painter.rect_filled(r, 3.0, fill);
            let sq = Rect::from_center_size(r.center(), vec2(9.0, 9.0));
            painter.rect_filled(
                sq,
                1.0,
                if playing {
                    Color32::from_gray(220)
                } else {
                    Color32::from_gray(90)
                },
            );
            self.hint(&resp, "Stop this track's clip");
            if resp.clicked() {
                self.session.send(SessionCmd::StopTrack(track.id));
            }
        }
        let stop_all = Rect::from_min_size(
            pos2(scene_x, foot_y),
            vec2(SCENE_W / 2.0 - GAP, FOOT_H - 4.0),
        );
        let add_scene = Rect::from_min_size(
            pos2(scene_x + SCENE_W / 2.0, foot_y),
            vec2(SCENE_W / 2.0 - GAP, FOOT_H - 4.0),
        );
        for (r, label, id) in [
            (stop_all, "Stop all", "sketch-stop-all"),
            (add_scene, "+ Scene", "sketch-add-scene"),
        ] {
            let resp = ui.interact(r, Id::unique(id), Sense::click());
            let fill = if resp.hovered() {
                Color32::from_rgb(0x3A, 0x3E, 0x46)
            } else {
                Color32::from_rgb(0x2E, 0x31, 0x37)
            };
            painter.rect_filled(r, 3.0, fill);
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(12.0),
                theme::TEXT,
            );
            if id == "sketch-stop-all" {
                self.hint(&resp, "Stop every clip at the next launch point");
                if resp.clicked() {
                    self.session.send(SessionCmd::StopAllClips);
                }
            } else {
                self.hint(&resp, "Add an empty scene at the bottom");
                if resp.clicked() {
                    self.session.edit(Command::AddScene {
                        scene: Scene::new(""),
                        index: rows,
                        slots: vec![],
                        clips: vec![],
                    });
                }
            }
        }

        if any_queued {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// Moves (or copies) a dragged clip onto another cell.
    fn drop_clip(&mut self, doc: &Document, from: Cell, to: Cell, copy: bool) {
        if from == to {
            return;
        }
        if copy {
            let Some(slot) = doc.slot(from.track, from.scene) else {
                return;
            };
            let Some(content) = doc.clip(slot.clip) else {
                return;
            };
            let dup = content.duplicate();
            self.session.edit_gesture(
                Command::SetSlot {
                    track: to.track,
                    scene: to.scene,
                    slot: Some(SlotClip {
                        launch: slot.launch,
                        ..SlotClip::new(dup.id)
                    }),
                    clip: Some(dup),
                },
                None,
                Some("Copy clip".into()),
            );
        } else {
            self.session.edit(Command::MoveSlot {
                track: from.track,
                scene: from.scene,
                to_track: to.track,
                to_scene: to.scene,
            });
        }
        self.select_cell(to);
    }
}
