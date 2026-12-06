use egui::{Color32, CornerRadius, Stroke, Visuals};

pub const ACCENT: Color32 = Color32::from_rgb(0x5B, 0x8D, 0xE0);
pub const PLAY: Color32 = Color32::from_rgb(0x6C, 0xBF, 0x6A);
pub const RECORD: Color32 = Color32::from_rgb(0xE0, 0x5A, 0x5A);
pub const MUTE: Color32 = Color32::from_rgb(0xE8, 0xA8, 0x4A);
pub const SOLO: Color32 = Color32::from_rgb(0xC9, 0xC9, 0x4E);
pub const GRID_BG: Color32 = Color32::from_rgb(0x1E, 0x20, 0x24);
pub const GRID_BLACK_ROW: Color32 = Color32::from_rgb(0x19, 0x1B, 0x1E);
pub const GRID_LINE: Color32 = Color32::from_rgb(0x2A, 0x2D, 0x32);
pub const GRID_BEAT: Color32 = Color32::from_rgb(0x36, 0x3A, 0x41);
pub const GRID_BAR: Color32 = Color32::from_rgb(0x50, 0x55, 0x5E);
pub const TEXT: Color32 = Color32::from_rgb(0xDC, 0xDF, 0xE4);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8A, 0x8F, 0x98);

pub fn apply(ctx: &egui::Context) {
    let mut v = Visuals::dark();
    v.selection.bg_fill = ACCENT.linear_multiply(0.6);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.corner_radius = CornerRadius::same(3);
    v.widgets.inactive.corner_radius = CornerRadius::same(3);
    v.widgets.hovered.corner_radius = CornerRadius::same(3);
    v.panel_fill = Color32::from_rgb(0x24, 0x26, 0x2B);
    v.window_fill = Color32::from_rgb(0x2A, 0x2D, 0x33);
    ctx.set_visuals(v);
}

pub fn track_color(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}
