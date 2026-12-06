//! The device panel (spec §6.3): the devices of the selected track or of
//! the master, each with a header (on/off, move, remove) and its
//! parameters in titled groups of knobs and option lists. The EQ and the
//! compressor also draw their curves; EQ bands can be dragged on theirs.

use crate::app::MusicerApp;
use crate::theme;
use crate::widgets::knob;
use egui::{Button, Color32, Id, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use musicer_devices::{compressor, eq};
use musicer_engine_api::{DeviceDescriptor, DeviceRole, ParamDesc, ParamMapping};
use musicer_model::{ChainRef, Command, Device, DeviceId, DeviceKind};
use std::collections::BTreeMap;

const CELL: f32 = 58.0;
const KNOB: f32 = 30.0;

/// The chain the panel shows, and the name and color of its owner.
pub(crate) struct ChainView {
    pub chain: ChainRef,
    pub name: String,
    pub color: Color32,
}

/// Normalized values of every parameter of a device (defaults filled in).
fn normalized_params(dev: &Device, desc: &DeviceDescriptor) -> Vec<f32> {
    desc.params
        .iter()
        .map(|p| {
            dev.params
                .get(p.key)
                .copied()
                .unwrap_or(p.normalized_default())
        })
        .collect()
}

/// A new device of a built-in type, with default parameters.
pub(crate) fn new_device(desc: &DeviceDescriptor) -> Device {
    Device {
        id: DeviceId::new(),
        kind: DeviceKind::Builtin {
            type_id: desc.type_id.to_owned(),
            version: desc.version,
        },
        name: desc.name.to_owned(),
        params: BTreeMap::new(),
        enabled: true,
    }
}

impl MusicerApp {
    fn chain_view(&self) -> Option<ChainView> {
        if self.show_master {
            return Some(ChainView {
                chain: ChainRef::Master,
                name: "Master".into(),
                color: theme::ACCENT,
            });
        }
        let doc = self.session.doc();
        let track = self.selected_track.and_then(|t| doc.track(t))?;
        Some(ChainView {
            chain: ChainRef::Track(track.id),
            name: track.name.clone(),
            color: theme::track_color(track.color),
        })
    }

    pub(crate) fn device_panel(&mut self, ui: &mut Ui) {
        let Some(view) = self.chain_view() else {
            return;
        };
        let doc = self.session.doc();
        let ids: Vec<DeviceId> = doc.chain(view.chain).unwrap_or_default().to_vec();
        egui::Panel::bottom("devices")
            .resizable(true)
            .default_size(300.0)
            .min_size(110.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&view.name).strong().color(view.color));
                    ui.label(RichText::new("devices").color(theme::TEXT_DIM));
                    self.add_effect_menu(ui, &view, ids.len());
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if ids.is_empty() {
                            ui.label(
                                RichText::new("No devices here yet. Add one with + Effect.")
                                    .color(theme::TEXT_DIM),
                            );
                        }
                        for (pos, id) in ids.iter().enumerate() {
                            if let Some(dev) = doc.device(*id) {
                                self.device_view(ui, &view, dev, pos, ids.len());
                            }
                        }
                    });
            });
    }

    fn add_effect_menu(&mut self, ui: &mut Ui, view: &ChainView, len: usize) {
        let r = ui.menu_button("+ Effect", |ui| {
            for desc in musicer_devices::descriptors()
                .iter()
                .filter(|d| d.role == DeviceRole::Effect)
            {
                if ui.button(desc.name).clicked() {
                    self.session.edit(Command::AddDevice {
                        chain: view.chain,
                        device: new_device(desc),
                        index: len,
                    });
                    ui.close();
                }
            }
        });
        self.hint(&r.response, "Add an effect at the end of this chain");
    }

    fn device_view(&mut self, ui: &mut Ui, view: &ChainView, dev: &Device, pos: usize, len: usize) {
        let DeviceKind::Builtin { type_id, .. } = &dev.kind;
        let desc = musicer_devices::descriptor(type_id);
        let id = Id::unique(("device", dev.id));
        let state =
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
        state
            .show_header(ui, |ui| self.device_header(ui, view, dev, pos, len))
            .body_unindented(|ui| match desc {
                Some(desc) => self.device_body(ui, view, dev, desc),
                None => {
                    ui.label(
                        RichText::new(format!(
                            "Unknown device type \"{type_id}\": it passes audio through unchanged."
                        ))
                        .color(theme::TEXT_DIM),
                    );
                }
            });
        ui.add_space(6.0);
    }

    fn device_header(
        &mut self,
        ui: &mut Ui,
        view: &ChainView,
        dev: &Device,
        pos: usize,
        len: usize,
    ) {
        let on = ui.add(
            Button::new(RichText::new(if dev.enabled { "On" } else { "Off" }).small())
                .selected(dev.enabled),
        );
        self.hint(
            &on,
            if dev.enabled {
                "Turn this device off (bypass)"
            } else {
                "Turn this device on"
            },
        );
        if on.clicked() {
            self.session.edit(Command::SetDeviceEnabled {
                device: dev.id,
                enabled: !dev.enabled,
            });
        }
        ui.label(RichText::new(&dev.name).strong().color(if dev.enabled {
            view.color
        } else {
            theme::TEXT_DIM
        }));
        let left = ui.add_enabled(pos > 0, Button::new("←").small());
        self.hint(&left, "Move earlier in the chain");
        if left.clicked() {
            self.session.edit(Command::MoveDevice {
                device: dev.id,
                index: pos - 1,
            });
        }
        let right = ui.add_enabled(pos + 1 < len, Button::new("→").small());
        self.hint(&right, "Move later in the chain");
        if right.clicked() {
            self.session.edit(Command::MoveDevice {
                device: dev.id,
                index: pos + 1,
            });
        }
        let remove = ui.add(Button::new("×").small());
        self.hint(&remove, "Remove this device (Ctrl+Z brings it back)");
        if remove.clicked() {
            self.session.edit(Command::RemoveDevice { device: dev.id });
        }
    }

    fn device_body(
        &mut self,
        ui: &mut Ui,
        view: &ChainView,
        dev: &Device,
        desc: &DeviceDescriptor,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            match desc.type_id {
                eq::TYPE_ID => self.eq_graph(ui, view, dev, desc),
                compressor::TYPE_ID => compressor_graph(ui, dev, desc),
                _ => {}
            }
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
                                .spacing(vec2(2.0, 4.0))
                                .show(ui, |ui| {
                                    for (n, &i) in members.iter().enumerate() {
                                        self.param_cell(ui, view, dev, i, &desc.params[i]);
                                        if (n + 1) % columns == 0 {
                                            ui.end_row();
                                        }
                                    }
                                });
                        });
                    });
            }
        });
    }

    fn param_cell(
        &mut self,
        ui: &mut Ui,
        view: &ChainView,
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
                self.choice_cell(ui, view, dev, index, p, options, doc_value);
            } else {
                self.knob_cell(ui, view, dev, p, doc_value);
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn choice_cell(
        &mut self,
        ui: &mut Ui,
        view: &ChainView,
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
            self.set_param(view, dev, p, p.mapping.to_normalized(selected as f32), None);
        }
        ui.label(RichText::new(p.name).small());
    }

    fn knob_cell(
        &mut self,
        ui: &mut Ui,
        view: &ChainView,
        dev: &Device,
        p: &ParamDesc,
        doc_value: f32,
    ) {
        let id = Id::unique(("param", dev.id, p.key));
        let mut v = self.shown(id, doc_value as f64);
        let r = knob(ui, &mut v, p.mapping.is_bipolar(), KNOB, view.color);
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
            self.set_param(view, dev, p, value, g);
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

    fn set_param(
        &mut self,
        view: &ChainView,
        dev: &Device,
        p: &ParamDesc,
        value: f32,
        gesture: Option<musicer_model::GestureId>,
    ) {
        self.session.edit_gesture(
            Command::SetParam {
                device: dev.id,
                key: p.key.to_owned(),
                value,
            },
            gesture,
            Some(format!("Change {} on {}", p.name, view.name)),
        );
    }

    /// The EQ's response curve with a draggable handle per band.
    fn eq_graph(&mut self, ui: &mut Ui, view: &ChainView, dev: &Device, desc: &DeviceDescriptor) {
        let values = normalized_params(dev, desc);
        let sample_rate = self.session.stream_info().sample_rate as f32;
        let curve = eq::EqCurve::new(&values, sample_rate);
        let (rect, _) = ui.allocate_exact_size(vec2(360.0, 150.0), Sense::hover());
        let graph = Graph {
            rect: rect.shrink(4.0),
            db_range: 24.0,
        };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, theme::GRID_BG);
        graph.grid(&painter);
        let points: Vec<Pos2> = (0..=180)
            .map(|i| {
                let x = graph.rect.left() + graph.rect.width() * i as f32 / 180.0;
                pos2(x, graph.y_of(curve.db_at(graph.hz_of(x))))
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, view.color)));

        for band in 0..eq::BANDS {
            let Some((hz, gain)) = eq::EqCurve::handle(&values, band) else {
                continue;
            };
            let center = pos2(graph.x_of(hz), graph.y_of(gain));
            let id = Id::unique(("eq-band", dev.id, band));
            let r = ui.interact(
                Rect::from_center_size(center, vec2(16.0, 16.0)),
                id,
                Sense::drag(),
            );
            let g = self.gesture(id, &r);
            if r.dragged()
                && let Some(p) = r.interact_pointer_pos()
            {
                let p = graph.rect.clamp(p);
                for (which, plain) in [(eq::FREQ, graph.hz_of(p.x)), (eq::GAIN, graph.db_of(p.y))] {
                    let i = eq::band_param(band, which);
                    let pd = &desc.params[i];
                    self.set_param(view, dev, pd, pd.mapping.to_normalized(plain), g);
                }
            }
            let active = r.hovered() || r.dragged();
            painter.circle(
                center,
                if active { 7.0 } else { 6.0 },
                if active {
                    view.color
                } else {
                    view.color.linear_multiply(0.6)
                },
                Stroke::new(1.0, Color32::WHITE),
            );
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                format!("{}", band + 1),
                egui::FontId::proportional(9.0),
                Color32::BLACK,
            );
            self.hint(
                &r,
                &format!("Band {}: {hz:.0} Hz, {gain:+.1} dB (drag)", band + 1),
            );
        }
    }
}

/// The compressor's input → output curve.
fn compressor_graph(ui: &mut Ui, dev: &Device, desc: &DeviceDescriptor) {
    let values = normalized_params(dev, desc);
    let curve = compressor::Curve::from_normalized(&values);
    let (rect, _) = ui.allocate_exact_size(vec2(150.0, 150.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, theme::GRID_BG);
    let r = rect.shrink(6.0);
    let at = |x_db: f32, y_db: f32| {
        pos2(
            r.left() + r.width() * (x_db + 60.0) / 60.0,
            r.bottom() - r.height() * ((y_db + 60.0) / 60.0).clamp(0.0, 1.0),
        )
    };
    for db in [-48.0, -36.0, -24.0, -12.0] {
        painter.line_segment([at(db, -60.0), at(db, 0.0)], (1.0, theme::GRID_LINE));
        painter.line_segment([at(-60.0, db), at(0.0, db)], (1.0, theme::GRID_LINE));
    }
    painter.line_segment([at(-60.0, -60.0), at(0.0, 0.0)], (1.0, theme::GRID_BAR));
    let points: Vec<Pos2> = (0..=60)
        .map(|i| {
            let x = -60.0 + i as f32;
            at(x, curve.output_db(x))
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(2.0, theme::ACCENT)));
    let t = at(curve.threshold, curve.output_db(curve.threshold));
    painter.circle_filled(t, 3.0, Color32::WHITE);
}

/// Maps frequency (log) and gain to points of an EQ graph.
struct Graph {
    rect: Rect,
    db_range: f32,
}

impl Graph {
    const LOW: f32 = 20.0;
    const HIGH: f32 = 20_000.0;

    fn x_of(&self, hz: f32) -> f32 {
        let f = (hz / Self::LOW).ln() / (Self::HIGH / Self::LOW).ln();
        self.rect.left() + self.rect.width() * f.clamp(0.0, 1.0)
    }

    fn hz_of(&self, x: f32) -> f32 {
        let f = ((x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0);
        Self::LOW * (Self::HIGH / Self::LOW).powf(f)
    }

    fn y_of(&self, db: f32) -> f32 {
        let f = (db / self.db_range).clamp(-1.0, 1.0);
        self.rect.center().y - f * self.rect.height() / 2.0
    }

    fn db_of(&self, y: f32) -> f32 {
        (self.rect.center().y - y) / (self.rect.height() / 2.0) * self.db_range
    }

    fn grid(&self, painter: &egui::Painter) {
        let r = self.rect;
        for hz in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
            let x = self.x_of(hz);
            let major = hz == 100.0 || hz == 1000.0 || hz == 10_000.0;
            let color = if major {
                theme::GRID_BEAT
            } else {
                theme::GRID_LINE
            };
            painter.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], (1.0, color));
            if major {
                painter.text(
                    pos2(x + 2.0, r.bottom() - 2.0),
                    egui::Align2::LEFT_BOTTOM,
                    if hz >= 1000.0 {
                        format!("{}k", hz / 1000.0)
                    } else {
                        format!("{hz}")
                    },
                    egui::FontId::proportional(9.0),
                    theme::TEXT_DIM,
                );
            }
        }
        for db in [-12.0, 0.0, 12.0] {
            let y = self.y_of(db);
            let color = if db == 0.0 {
                theme::GRID_BAR
            } else {
                theme::GRID_LINE
            };
            painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], (1.0, color));
        }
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
