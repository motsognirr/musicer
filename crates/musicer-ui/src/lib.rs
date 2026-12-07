//! Musicer's user interface (spec §6).
//!
//! The UI holds no domain state of its own: each frame it reads the latest
//! document snapshot and engine status from the session and turns input
//! into commands: transport, track list, the sketch grid, a step note
//! grid for the selected clip, the device panel, play mode and the
//! on-screen keyboard.

mod app;
mod device_view;
mod grid;
mod input;
mod keyboard_view;
mod panels;
mod sketch;
mod theme;
mod widgets;

#[cfg(test)]
mod tests;

pub use app::MusicerApp;

/// Opens the main window and runs until it is closed.
pub fn run(session: musicer_session::Session) -> eframe::Result {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Musicer")
            .with_app_id("musicer")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0]),
        ..Default::default()
    };
    // Lower input-to-screen latency; the UI only repaints on demand.
    options.wgpu_options.surface.present_mode = eframe::wgpu::PresentMode::AutoNoVsync;
    options.wgpu_options.surface.desired_maximum_frame_latency = Some(1);
    eframe::run_native(
        "musicer",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            session.set_repaint(move || ctx.request_repaint());
            Ok(Box::new(MusicerApp::new(session)))
        }),
    )
}
