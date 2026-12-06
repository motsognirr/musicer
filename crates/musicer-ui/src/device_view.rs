//! The device panel (spec §6.3): the selected track's devices, each with
//! its parameters in titled groups of knobs and option lists.

use crate::app::MusicerApp;
use crate::theme;
use crate::widgets::knob;
use egui::{Color32, Id, RichText, Ui};
use musicer_engine_api::{DeviceDescriptor, ParamDesc, ParamMapping};
use musicer_model::{Command, Device, DeviceKind, Track};

const CELL: f32 = 58.0;
const KNOB: f32 = 30.0;

impl MusicerApp {
    pub(crate) fn device_panel(&mut self, ui: &mut Ui) {
        let doc = self.session.doc();
        let Some(track) = self.selected_track.and_then(|t| doc.track(t).cloned()) else {
            return;
        };
        egui::Panel::bottom("devices")
            .resizable(true)
            .default_size(300.0)
            .min_size(110.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add_space(4.0);
                        for dev_id in &track.chain {
                            let Some(dev) = doc.device(*dev_id) else {
                                continue;
                            };
                            let DeviceKind::Builtin { type_id, .. } = &dev.kind;
                            match musicer_devices::descriptor(type_id) {
                                Some(desc) => self.device_view(ui, &track, dev, desc),
                                None => {
                                    ui.label(format!("Unknown device {type_id}"));
                                }
                            }
                        }
                    });
            });
    }

    fn device_view(&mut self, ui: &mut Ui, track: &Track, dev: &Device, desc: &DeviceDescriptor) {
        ui.label(
            RichText::new(desc.name)
                .strong()
                .color(theme::track_color(track.color)),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for (group, members) in desc.grouped() {
                egui::Frame::group(ui.style())
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            if !group.name.is_empty() {
                                ui.label(RichText::new(group.name).small().color(theme::TEXT_DIM));
                            }
                            let columns = match group.columns {
                                0 => members.len().min(8),
                                c => c as usize,
                            };
                            egui::Grid::new(("params", dev.id, group.name))
                                .spacing(egui::vec2(2.0, 4.0))
                                .show(ui, |ui| {
                                    for (n, &i) in members.iter().enumerate() {
                                        self.param_cell(ui, track, dev, i, &desc.params[i]);
                                        if (n + 1) % columns == 0 {
                                            ui.end_row();
                                        }
                                    }
                                });
                        });
                    });
            }
        });
        ui.add_space(6.0);
    }

    fn param_cell(
        &mut self,
        ui: &mut Ui,
        track: &Track,
        dev: &Device,
        index: usize,
        p: &ParamDesc,
    ) {
        let doc_value = dev
            .params
            .get(p.key)
            .copied()
            .unwrap_or(p.normalized_default());
        ui.vertical_centered(|ui| {
            ui.set_width(CELL);
            if let ParamMapping::Choice(options) = p.mapping {
                self.choice_cell(ui, track, dev, index, p, options, doc_value);
            } else {
                self.knob_cell(ui, track, dev, p, doc_value);
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn choice_cell(
        &mut self,
        ui: &mut Ui,
        track: &Track,
        dev: &Device,
        index: usize,
        p: &ParamDesc,
        options: &[&str],
        doc_value: f32,
    ) {
        ui.add_space(2.0);
        let mut selected = p.mapping.to_plain(doc_value) as usize;
        let before = selected;
        let response = egui::ComboBox::from_id_salt(("choice", dev.id, index))
            .width(CELL - 4.0)
            .truncate()
            .selected_text(RichText::new(options.get(selected).copied().unwrap_or("?")).small())
            .show_ui(ui, |ui| {
                for (i, name) in options.iter().enumerate() {
                    ui.selectable_value(&mut selected, i, *name);
                }
            })
            .response;
        self.hint(
            &response,
            &format!("{}: {}", p.name, options.get(selected).unwrap_or(&"?")),
        );
        if selected != before {
            self.session.edit_gesture(
                Command::SetParam {
                    device: dev.id,
                    key: p.key.to_owned(),
                    value: p.mapping.to_normalized(selected as f32),
                },
                None,
                Some(format!("Change {} on {}", p.name, track.name)),
            );
        }
        ui.label(RichText::new(p.name).small());
    }

    fn knob_cell(
        &mut self,
        ui: &mut Ui,
        track: &Track,
        dev: &Device,
        p: &ParamDesc,
        doc_value: f32,
    ) {
        let id = Id::unique(("param", dev.id, p.key));
        let mut v = self.shown(id, doc_value as f64);
        let color = theme::track_color(track.color);
        let r = knob(ui, &mut v, p.mapping.is_bipolar(), KNOB, color);
        // Whole-number parameters move in steps; the drag itself stays
        // smooth so small movements still add up.
        let sent = snap(p, v as f32);
        self.hint(
            &r,
            &format!(
                "{}: {} (drag; Shift: fine; double-click: default)",
                p.name,
                p.format(sent)
            ),
        );
        let g = self.gesture(id, &r);
        if r.double_clicked() {
            v = p.normalized_default() as f64;
        }
        let value = if r.double_clicked() {
            v as f32
        } else {
            snap(p, v as f32)
        };
        if (r.changed() || r.double_clicked()) && value != doc_value {
            self.session.edit_gesture(
                Command::SetParam {
                    device: dev.id,
                    key: p.key.to_owned(),
                    value,
                },
                g,
                Some(format!("Change {} on {}", p.name, track.name)),
            );
        }
        self.remember(id, &r, v);
        ui.label(RichText::new(p.name).small());
        ui.label(
            RichText::new(p.format(value))
                .small()
                .color(if r.dragged() {
                    Color32::WHITE
                } else {
                    theme::TEXT_DIM
                }),
        );
    }
}

/// The normalized value a parameter actually takes (steps for whole numbers).
fn snap(p: &ParamDesc, v: f32) -> f32 {
    if p.mapping.is_discrete() {
        p.mapping.to_normalized(p.mapping.to_plain(v))
    } else {
        v
    }
}
