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
