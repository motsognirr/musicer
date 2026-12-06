//! Small shared widgets and helpers.

use egui::{Color32, Rect, Response, Sense, Ui, Vec2};
use musicer_dsp::gain_to_db;

/// Vertical stereo peak meter, -60 dB to +6 dB.
pub fn meter(ui: &mut Ui, peaks: (f32, f32), size: Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, Color32::from_gray(20));
    let half = rect.width() / 2.0;
    for (i, peak) in [peaks.0, peaks.1].into_iter().enumerate() {
        let db = gain_to_db(peak);
        let frac = ((db + 60.0) / 66.0).clamp(0.0, 1.0);
        let x0 = rect.left() + i as f32 * half + 1.0;
        let bar = Rect::from_min_max(
            egui::pos2(x0, rect.bottom() - frac * rect.height()),
            egui::pos2(x0 + half - 2.0, rect.bottom()),
        );
        let color = if db > 0.0 {
            crate::theme::RECORD
        } else if db > -6.0 {
            crate::theme::MUTE
        } else {
            crate::theme::PLAY
        };
        painter.rect_filled(bar, 1.0, color);
    }
    // 0 dB tick.
    let y = rect.bottom() - (60.0 / 66.0) * rect.height();
    painter.line_segment(
        [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
        (1.0, Color32::from_gray(90)),
    );
    response.on_hover_text(format!("{:.1} dB", gain_to_db(peaks.0.max(peaks.1))))
}

/// Falling peak meter values, decaying at 24 dB per second.
#[derive(Clone, Copy, Debug, Default)]
pub struct MeterValue(pub f32, pub f32);

impl MeterValue {
    pub fn update(&mut self, peak: (f32, f32), dt: f32) {
        let decay = 10f32.powf(-24.0 * dt / 20.0);
        self.0 = (self.0 * decay).max(peak.0);
        self.1 = (self.1 * decay).max(peak.1);
    }

    pub fn is_active(&self) -> bool {
        self.0 > 1e-3 || self.1 > 1e-3
    }
}

/// A rotary knob for a normalized value (0..1). Drag up or down to turn it;
/// hold Shift for fine steps. Bipolar knobs draw their arc from the center.
/// The caller handles double-click (reset) and undo gestures.
pub fn knob(ui: &mut Ui, value: &mut f64, bipolar: bool, size: f32, color: Color32) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click_and_drag());
    if response.dragged() {
        let dy = -response.drag_delta().y as f64;
        if dy != 0.0 {
            let fine = ui.input(|i| i.modifiers.shift);
            let per_point = if fine { 0.0008 } else { 0.005 };
            let new = (*value + dy * per_point).clamp(0.0, 1.0);
            if new != *value {
                *value = new;
                response.mark_changed();
            }
        }
    }
    let painter = ui.painter_at(rect.expand(2.0));
    let center = rect.center();
    let radius = size * 0.5 - 2.0;
    // 270° of travel, from lower left (0) to lower right (1).
    let start = std::f32::consts::PI * 0.75;
    let sweep = std::f32::consts::PI * 1.5;
    let angle = |v: f32| start + sweep * v;
    let point = |a: f32, r: f32| center + Vec2::new(a.cos(), a.sin()) * r;
    let arc = |from: f32, to: f32| -> Vec<egui::Pos2> {
        let steps = (((to - from).abs() / sweep) * 32.0).ceil().max(1.0) as usize;
        (0..=steps)
            .map(|i| point(from + (to - from) * i as f32 / steps as f32, radius))
            .collect()
    };
    let active = response.hovered() || response.dragged();
    painter.circle_filled(
        center,
        radius - 3.0,
        Color32::from_gray(if active { 52 } else { 42 }),
    );
    painter.add(egui::Shape::line(
        arc(angle(0.0), angle(1.0)),
        egui::Stroke::new(3.0, Color32::from_gray(30)),
    ));
    let v = *value as f32;
    let from = if bipolar { angle(0.5) } else { angle(0.0) };
    if (angle(v) - from).abs() > 1e-3 {
        painter.add(egui::Shape::line(
            arc(from, angle(v)),
            egui::Stroke::new(3.0, color),
        ));
    }
    painter.line_segment(
        [
            point(angle(v), radius * 0.25),
            point(angle(v), radius - 3.0),
        ],
        egui::Stroke::new(2.0, Color32::from_gray(225)),
    );
    response
}
