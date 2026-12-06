//! Menu, transport bar, track list, device panel, status line and dialogs.

use crate::app::{AfterDiscard, Dialog, MusicerApp};
use crate::theme;
use crate::widgets::meter;
use egui::{Align, Button, Color32, DragValue, Id, Layout, RichText, Slider};
use musicer_model::template::{DEFAULT_INSTRUMENT, TRACK_COLORS, instrument_track};
use musicer_model::{Command, DeviceKind, LoopRegion, MAX_DB, MIN_DB};
use musicer_session::SessionCmd;
use musicer_time::{MusicalTime, TimeSignature};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

impl MusicerApp {
    pub(crate) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.add(Button::new("New").shortcut_text("Ctrl+N")).clicked() {
                        self.request_new();
                    }
                    if ui
                        .add(Button::new("Open…").shortcut_text("Ctrl+O"))
                        .clicked()
                    {
                        self.request_dialog(Dialog::open_default());
                    }
                    if ui
                        .add(Button::new("Save").shortcut_text("Ctrl+S"))
                        .clicked()
                    {
                        self.save();
                    }
                    if ui
                        .add(Button::new("Save As…").shortcut_text("Ctrl+Shift+S"))
                        .clicked()
                    {
                        self.open_save_as();
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    let h = self.session.history();
                    let undo = h
                        .undo
                        .as_deref()
                        .map_or("Undo".into(), |l| format!("Undo {l}"));
                    let redo = h
                        .redo
                        .as_deref()
                        .map_or("Redo".into(), |l| format!("Redo {l}"));
                    if ui
                        .add_enabled(h.undo.is_some(), Button::new(undo).shortcut_text("Ctrl+Z"))
                        .clicked()
                    {
                        self.session.send(SessionCmd::Undo);
                    }
                    if ui
                        .add_enabled(
                            h.redo.is_some(),
                            Button::new(redo).shortcut_text("Ctrl+Shift+Z"),
                        )
                        .clicked()
                    {
                        self.session.send(SessionCmd::Redo);
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.checkbox(
                        &mut self.show_keyboard,
                        "On-screen keyboard  (Ctrl+Shift+K)",
                    );
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("Keyboard shortcuts").clicked() {
                        self.dialog = Some(Dialog::Shortcuts);
                    }
                });
            });
        });
    }

    pub(crate) fn transport_bar(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        let status = self.session.status();
        let playing = status.playing.load(Ordering::Relaxed);
        let position = MusicalTime(status.position_ticks.load(Ordering::Relaxed));
        let load = status.dsp_load();
        let xruns = status.xruns.load(Ordering::Relaxed);
        let buffer_size = status.buffer_size.load(Ordering::Relaxed);
        egui::Panel::top("transport").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let play = ui.add(
                    Button::new(RichText::new(if playing { "⏹" } else { "▶" }).size(18.0))
                        .selected(playing)
                        .min_size(egui::vec2(36.0, 28.0)),
                );
                self.hint(
                    &play,
                    "Play / stop (Space). Stop twice returns to the start.",
                );
                if play.clicked() {
                    self.session.send(SessionCmd::TogglePlay);
                }
                let looping = doc.loop_region.enabled;
                let lp = ui.add(
                    Button::new(RichText::new("🔁").size(16.0))
                        .selected(looping)
                        .min_size(egui::vec2(32.0, 28.0)),
                );
                self.hint(&lp, "Loop on/off (L, or Alt+L in play mode)");
                if lp.clicked() {
                    let region = LoopRegion {
                        enabled: !looping,
                        ..doc.loop_region
                    };
                    self.session.edit(Command::SetLoop { region });
                }
                let metro = self.session.metronome();
                let mt = ui.add(
                    Button::new(RichText::new("𝅘𝅥 Click").size(14.0))
                        .selected(metro)
                        .min_size(egui::vec2(32.0, 28.0)),
                );
                self.hint(&mt, "Metronome on/off (M, or Alt+M in play mode)");
                if mt.clicked() {
                    self.session.send(SessionCmd::SetMetronome(!metro));
                }
                ui.separator();

                // Position.
                let bbt = doc.time.signature.bar_beat_tick(position);
                let pos = ui.label(RichText::new(bbt.to_string()).monospace().size(18.0));
                self.hint(&pos, "Playhead: bar.beat.tick (Home returns to the start)");

                ui.separator();
                // Tempo.
                let id = Id::unique("tempo");
                let doc_bpm = doc.time.tempo.bpm_at(MusicalTime::ZERO);
                let mut bpm = self.shown(id, doc_bpm);
                let r = ui.add(
                    DragValue::new(&mut bpm)
                        .range(20.0..=999.0)
                        .speed(0.2)
                        .fixed_decimals(2)
                        .suffix(" BPM"),
                );
                self.hint(&r, "Tempo: drag, or double-click to type");
                let g = self.gesture(id, &r);
                if r.changed() {
                    self.session
                        .edit_gesture(Command::SetTempo { bpm }, g, None);
                }
                self.remember(id, &r, bpm);

                // Time signature.
                let sig = doc.time.signature.signature_at(MusicalTime::ZERO);
                let mut num = sig.numerator as u32;
                let r = ui.add(DragValue::new(&mut num).range(1..=32).speed(0.05));
                self.hint(&r, "Beats per bar");
                if r.changed() {
                    let signature = TimeSignature {
                        numerator: num as u8,
                        ..sig
                    };
                    self.session.edit(Command::SetTimeSignature { signature });
                }
                ui.label(format!("/ {}", sig.denominator));

                ui.separator();
                let pm = ui.add(
                    Button::new(RichText::new("⌨ Play mode").strong())
                        .selected(self.play_mode)
                        .min_size(egui::vec2(0.0, 28.0)),
                );
                self.hint(
                    &pm,
                    "Play mode: letter keys play notes (toggle with the key left of 1)",
                );
                if pm.clicked() {
                    let on = !self.play_mode;
                    self.set_play_mode(on);
                }
                if self.play_mode {
                    ui.label(
                        RichText::new(format!(
                            "{} · vel {}",
                            musicer_midi::note_name(self.keyboard.base_note()),
                            self.keyboard.velocity()
                        ))
                        .color(theme::TEXT_DIM),
                    )
                    .on_hover_text("← → octave · ↓ ↑ velocity · Shift = sustain");
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let info = self.session.stream_info();
                    let audio = format!(
                        "{} · {} Hz · {} ({:.1} ms)",
                        info.backend,
                        info.sample_rate,
                        buffer_size,
                        info.latency_ms()
                    );
                    ui.label(RichText::new(audio).color(theme::TEXT_DIM).small());
                    let cpu_color = if load > 0.8 {
                        theme::RECORD
                    } else {
                        theme::TEXT_DIM
                    };
                    let cpu = ui.label(
                        RichText::new(format!("DSP {:>3.0}%", load * 100.0))
                            .color(cpu_color)
                            .monospace(),
                    );
                    self.hint(&cpu, "Share of each audio period spent processing");
                    if xruns > 0 {
                        ui.label(RichText::new(format!("{xruns} dropouts")).color(theme::RECORD))
                            .on_hover_text("Audio buffer underruns since start");
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    pub(crate) fn status_line(&mut self, ui: &mut egui::Ui) {
        let status = self.status_text();
        let play_mode = self.play_mode;
        let project = self.session.project();
        egui::Panel::bottom("status")
            .exact_size(22.0)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    match status {
                        Some((text, true)) => ui.label(RichText::new(text).color(theme::RECORD)),
                        Some((text, false)) => ui.label(RichText::new(text).color(theme::TEXT_DIM)),
                        None => ui.label(""),
                    };
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(p) = &project.path {
                            ui.label(
                                RichText::new(p.display().to_string())
                                    .small()
                                    .color(theme::TEXT_DIM),
                            );
                        }
                        if play_mode {
                            ui.label(
                                RichText::new("Play mode: keys play notes")
                                    .small()
                                    .color(theme::ACCENT),
                            );
                        }
                    });
                });
            });
    }

    pub(crate) fn track_list(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        egui::Panel::left("tracks")
            .resizable(true)
            .default_size(300.0)
            .min_size(240.0)
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.heading("Tracks");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let add = ui.button("+ Add");
                        self.hint(&add, "Add an instrument track");
                        if add.clicked() {
                            let n = doc.tracks.len();
                            let name = format!("Sine {}", n + 1);
                            let (track, device, clip) = instrument_track(
                                &name,
                                TRACK_COLORS[n % TRACK_COLORS.len()],
                                DEFAULT_INSTRUMENT,
                                MusicalTime::beats(16),
                            );
                            self.selected_track = Some(track.id);
                            self.session.edit(Command::AddTrack {
                                track,
                                devices: vec![device],
                                clips: vec![clip],
                                index: n,
                            });
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for track in doc.tracks.iter() {
                        let selected = self.selected_track == Some(track.id);
                        let color = theme::track_color(track.color);
                        let frame = egui::Frame::new()
                            .fill(if selected {
                                Color32::from_rgb(0x33, 0x37, 0x3F)
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(if selected {
                                egui::Stroke::new(1.0, color)
                            } else {
                                egui::Stroke::NONE
                            })
                            .corner_radius(4)
                            .inner_margin(6);
                        let row = frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(6.0, 54.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(rect, 2.0, color);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&track.name).strong());
                                        if selected {
                                            ui.label(
                                                RichText::new("● armed")
                                                    .small()
                                                    .color(theme::RECORD),
                                            )
                                            .on_hover_text(
                                                "The selected track receives the keyboard",
                                            );
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        let m = ui.add(
                                            Button::new(RichText::new("M").strong())
                                                .selected(track.mixer.mute)
                                                .fill(if track.mixer.mute {
                                                    theme::MUTE.linear_multiply(0.5)
                                                } else {
                                                    Color32::TRANSPARENT
                                                }),
                                        );
                                        self.hint(&m, "Mute (0, or Alt+0 in play mode)");
                                        if m.clicked() {
                                            self.session.edit(Command::SetTrackMute {
                                                track: track.id,
                                                mute: !track.mixer.mute,
                                            });
                                        }
                                        let s = ui.add(
                                            Button::new(RichText::new("S").strong())
                                                .selected(track.mixer.solo)
                                                .fill(if track.mixer.solo {
                                                    theme::SOLO.linear_multiply(0.5)
                                                } else {
                                                    Color32::TRANSPARENT
                                                }),
                                        );
                                        self.hint(&s, "Solo (S, or Alt+S in play mode)");
                                        if s.clicked() {
                                            self.session.edit(Command::SetTrackSolo {
                                                track: track.id,
                                                solo: !track.mixer.solo,
                                            });
                                        }
                                        let id = Id::unique(("volume", track.id));
                                        let mut db = self.shown(id, track.mixer.volume_db as f64);
                                        let r = ui.add(
                                            Slider::new(&mut db, MIN_DB as f64..=MAX_DB as f64)
                                                .show_value(false),
                                        );
                                        self.hint(
                                            &r,
                                            &format!("Volume {db:.1} dB (double-click: 0 dB)"),
                                        );
                                        let g = self.gesture(id, &r);
                                        if r.double_clicked() {
                                            db = 0.0;
                                        }
                                        if r.changed() || r.double_clicked() {
                                            self.session.edit_gesture(
                                                Command::SetTrackVolume {
                                                    track: track.id,
                                                    db: db as f32,
                                                },
                                                g,
                                                None,
                                            );
                                        }
                                        self.remember(id, &r, db);
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("Pan").small().color(theme::TEXT_DIM),
                                        );
                                        let id = Id::unique(("pan", track.id));
                                        let mut pan = self.shown(id, track.mixer.pan as f64);
                                        let r = ui.add(
                                            Slider::new(&mut pan, -1.0..=1.0).show_value(false),
                                        );
                                        self.hint(
                                            &r,
                                            &format!(
                                                "Pan {} (double-click: center)",
                                                pan_text(pan)
                                            ),
                                        );
                                        let g = self.gesture(id, &r);
                                        if r.double_clicked() {
                                            pan = 0.0;
                                        }
                                        if r.changed() || r.double_clicked() {
                                            self.session.edit_gesture(
                                                Command::SetTrackPan {
                                                    track: track.id,
                                                    pan: pan as f32,
                                                },
                                                g,
                                                None,
                                            );
                                        }
                                        self.remember(id, &r, pan);
                                    });
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let v = self.meters.get(&track.id).copied().unwrap_or_default();
                                    meter(ui, (v.0, v.1), egui::vec2(10.0, 54.0));
                                });
                            });
                        });
                        let resp = row.response.interact(egui::Sense::click());
                        if resp.clicked() {
                            self.selected_track = Some(track.id);
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Delete track").clicked() {
                                self.session.edit(Command::RemoveTrack { track: track.id });
                            }
                        });
                        ui.add_space(2.0);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Master").strong());
                        let id = Id::unique("master-volume");
                        let mut db = self.shown(id, doc.master.volume_db as f64);
                        let r = ui.add(
                            Slider::new(&mut db, MIN_DB as f64..=MAX_DB as f64).show_value(false),
                        );
                        self.hint(&r, &format!("Master volume {db:.1} dB"));
                        let g = self.gesture(id, &r);
                        if r.changed() {
                            self.session.edit_gesture(
                                Command::SetMasterVolume { db: db as f32 },
                                g,
                                None,
                            );
                        }
                        self.remember(id, &r, db);
                        let v = self.master_meter;
                        meter(ui, (v.0, v.1), egui::vec2(10.0, 40.0));
                    });
                });
            });
    }

    pub(crate) fn device_panel(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        let Some(track) = self.selected_track.and_then(|t| doc.track(t).cloned()) else {
            return;
        };
        egui::Panel::bottom("devices")
            .resizable(true)
            .default_size(150.0)
            .min_size(110.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for dev_id in &track.chain {
                        let Some(dev) = doc.device(*dev_id) else {
                            continue;
                        };
                        let DeviceKind::Builtin { type_id, .. } = &dev.kind;
                        let Some(desc) = musicer_devices::descriptor(type_id) else {
                            ui.label(format!("Unknown device {type_id}"));
                            continue;
                        };
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(desc.name)
                                        .strong()
                                        .color(theme::track_color(track.color)),
                                );
                                ui.horizontal(|ui| {
                                    for p in desc.params {
                                        ui.vertical(|ui| {
                                            ui.set_width(64.0);
                                            let id = Id::unique(("param", dev.id, p.key));
                                            let doc_value =
                                                dev.params.get(p.key).copied().unwrap_or(p.default);
                                            let mut v = self.shown(id, doc_value as f64);
                                            let r = ui.add(
                                                Slider::new(&mut v, 0.0..=1.0)
                                                    .vertical()
                                                    .show_value(false),
                                            );
                                            self.hint(
                                                &r,
                                                &format!(
                                                    "{}: {} (double-click: default)",
                                                    p.name,
                                                    p.format(v as f32)
                                                ),
                                            );
                                            let g = self.gesture(id, &r);
                                            if r.double_clicked() {
                                                v = p.default as f64;
                                            }
                                            if r.changed() || r.double_clicked() {
                                                let label =
                                                    format!("Change {} on {}", p.name, track.name);
                                                self.session.edit_gesture(
                                                    Command::SetParam {
                                                        device: dev.id,
                                                        key: p.key.to_owned(),
                                                        value: v as f32,
                                                    },
                                                    g,
                                                    Some(label),
                                                );
                                            }
                                            self.remember(id, &r, v);
                                            ui.label(RichText::new(p.name).small());
                                            ui.label(
                                                RichText::new(p.format(v as f32))
                                                    .small()
                                                    .color(theme::TEXT_DIM),
                                            );
                                        });
                                    }
                                });
                            });
                        });
                    }
                });
            });
    }

    pub(crate) fn dialogs(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        let mut close = false;
        match dialog {
            Dialog::SaveAs { mut path } => {
                egui::Modal::new(Id::unique("save-as")).show(&ctx, |ui| {
                    ui.heading("Save project as");
                    ui.label("Project folder:");
                    let r = ui.add(egui::TextEdit::singleline(&mut path).desired_width(480.0));
                    r.request_focus();
                    ui.horizontal(|ui| {
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.button("Save").clicked() || enter {
                            self.session
                                .send(SessionCmd::Save(Some(PathBuf::from(path.trim()))));
                            close = true;
                        }
                        if ui.button("Cancel").clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            close = true;
                        }
                    });
                });
                if !close {
                    self.dialog = Some(Dialog::SaveAs { path });
                }
            }
            Dialog::Open { mut path } => {
                egui::Modal::new(Id::unique("open")).show(&ctx, |ui| {
                    ui.heading("Open project");
                    ui.label("Project folder (….musicer):");
                    let r = ui.add(egui::TextEdit::singleline(&mut path).desired_width(480.0));
                    r.request_focus();
                    ui.horizontal(|ui| {
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.button("Open").clicked() || enter {
                            self.open_path(PathBuf::from(path.trim()));
                            close = true;
                        }
                        if ui.button("Cancel").clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            close = true;
                        }
                    });
                });
                if !close {
                    self.dialog = Some(Dialog::Open { path });
                }
            }
            Dialog::ConfirmDiscard(then) => {
                let mut choice = None;
                egui::Modal::new(Id::unique("discard")).show(&ctx, |ui| {
                    ui.heading("Unsaved changes");
                    ui.label("This project has changes that are not saved.");
                    ui.horizontal(|ui| {
                        if matches!(then, AfterDiscard::Quit)
                            && ui.button("Save and quit").clicked()
                        {
                            self.session.send(SessionCmd::Save(None));
                            choice = Some(true);
                        }
                        if ui.button("Discard changes").clicked() {
                            choice = Some(true);
                        }
                        if ui.button("Cancel").clicked()
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            choice = Some(false);
                        }
                    });
                });
                match choice {
                    Some(true) => {
                        self.dialog = None;
                        self.after_discard(&ctx, then);
                        return;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            }
            Dialog::Shortcuts => {
                egui::Modal::new(Id::unique("shortcuts")).show(&ctx, |ui| {
                    ui.heading("Keyboard shortcuts");
                    egui::Grid::new("keys").striped(true).show(ui, |ui| {
                        for (k, v) in SHORTCUTS {
                            ui.label(RichText::new(*k).monospace());
                            ui.label(*v);
                            ui.end_row();
                        }
                    });
                    if ui.button("Close").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        close = true;
                    }
                });
            }
        }
        if close {
            self.dialog = None;
        }
    }
}

fn pan_text(pan: f64) -> String {
    if pan.abs() < 0.005 {
        "center".into()
    } else if pan < 0.0 {
        format!("{:.0}% left", -pan * 100.0)
    } else {
        format!("{:.0}% right", pan * 100.0)
    }
}

const SHORTCUTS: &[(&str, &str)] = &[
    ("Space", "Play / stop"),
    ("Shift+Space", "Play from the start"),
    ("Home", "Return to the start"),
    ("` (left of 1)", "Play mode on/off"),
    ("Z X C … / Q W E …", "Play notes (play mode)"),
    ("← →", "Octave down / up (play mode)"),
    ("↓ ↑", "Velocity down / up (play mode)"),
    ("Shift (hold)", "Sustain (play mode)"),
    ("L / Alt+L", "Loop on/off"),
    ("M / Alt+M", "Metronome on/off"),
    ("0 / Alt+0", "Mute selected track"),
    ("S / Alt+S", "Solo selected track"),
    ("Ctrl+Z", "Undo"),
    ("Ctrl+Shift+Z, Ctrl+Y", "Redo"),
    ("Ctrl+S / Ctrl+Shift+S", "Save / Save as"),
    ("Ctrl+O / Ctrl+N", "Open / New"),
    ("Ctrl+Shift+K", "On-screen keyboard"),
];
