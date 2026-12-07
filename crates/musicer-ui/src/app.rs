use crate::sketch::Cell;
use crate::widgets::MeterValue;
use egui::{Id, Response};
use musicer_engine_api::LiveEvent;
use musicer_midi::ComputerKeyboard;
use musicer_model::{ClipId, Document, GestureId, SceneId, SlotClip, TrackId};
use musicer_session::{Notice, NoticeLevel, Session, SessionCmd};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What to do after the user confirms discarding unsaved changes.
#[derive(Clone, Debug)]
pub(crate) enum AfterDiscard {
    New,
    Open,
    Quit,
}

/// What a rename dialog renames.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Rename {
    Clip(ClipId),
    Scene(SceneId),
}

#[derive(Clone, Debug)]
pub(crate) enum Dialog {
    SaveAs { path: String },
    Open { path: String },
    ConfirmDiscard(AfterDiscard),
    Shortcuts,
    Rename { what: Rename, name: String },
}

impl Dialog {
    pub(crate) fn open_default() -> Self {
        let dir = musicer_session::default_project_path("Untitled");
        let dir = dir
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        Dialog::Open {
            path: format!("{dir}/"),
        }
    }
}

pub struct MusicerApp {
    pub(crate) session: Session,
    pub(crate) selected_track: Option<TrackId>,
    /// The selected grid cell. The note editor shows its clip when it is on
    /// the selected track.
    pub(crate) selected_cell: Option<Cell>,
    /// The selected cell's scene or track is still being created: edits
    /// are asynchronous, so its absence doesn't mean it was removed.
    pub(crate) cell_pending: bool,
    /// The selected track when the cell selection was last matched to it.
    cell_track: Option<TrackId>,
    /// The device panel shows the master chain instead of the track's.
    pub(crate) show_master: bool,
    armed: Vec<TrackId>,
    pub(crate) play_mode: bool,
    pub(crate) keyboard: ComputerKeyboard,
    pub(crate) sustain: bool,
    pub(crate) text_focus_before: bool,
    pub(crate) show_keyboard: bool,
    gesture_seq: u64,
    active_gestures: HashMap<Id, GestureId>,
    /// Values of controls being dragged, shown until the document catches up.
    pub(crate) overrides: HashMap<Id, f64>,
    pub(crate) hint: Option<String>,
    notice: Option<(Notice, Instant)>,
    pub(crate) meters: HashMap<TrackId, MeterValue>,
    pub(crate) master_meter: MeterValue,
    last_frame: Instant,
    pub(crate) dialog: Option<Dialog>,
    /// Notes auditioned from the grid, released after a moment.
    pub(crate) audition_offs: Vec<(u8, Instant)>,
    allow_close: bool,
    last_title: String,
}

impl MusicerApp {
    pub fn new(session: Session) -> Self {
        let first = session.doc().tracks.front().map(|t| t.id);
        for note in session.startup_notes() {
            tracing::info!("audio: {note}");
        }
        let info = session.stream_info();
        tracing::info!(
            "audio: {} ({}), {} Hz, {} frames ({:.1} ms)",
            info.backend,
            info.device,
            info.sample_rate,
            info.buffer_size,
            info.latency_ms()
        );
        Self {
            session,
            selected_track: first,
            selected_cell: None,
            cell_pending: false,
            cell_track: None,
            show_master: false,
            armed: Vec::new(),
            play_mode: true,
            keyboard: ComputerKeyboard::default(),
            sustain: false,
            text_focus_before: false,
            show_keyboard: true,
            gesture_seq: 0,
            active_gestures: HashMap::new(),
            overrides: HashMap::new(),
            hint: None,
            notice: None,
            meters: HashMap::new(),
            master_meter: MeterValue::default(),
            last_frame: Instant::now(),
            dialog: None,
            audition_offs: Vec::new(),
            allow_close: false,
            last_title: String::new(),
        }
    }

    /// The gesture a control's change belongs to: one per drag, none for
    /// clicks and typed values (which are single undo steps anyway).
    pub(crate) fn gesture(&mut self, id: Id, response: &Response) -> Option<GestureId> {
        if response.drag_started()
            || (response.dragged() && !self.active_gestures.contains_key(&id))
        {
            self.gesture_seq += 1;
            self.active_gestures.insert(id, GestureId(self.gesture_seq));
        }
        let g = if response.dragged() || response.drag_stopped() {
            self.active_gestures.get(&id).copied()
        } else {
            None
        };
        if response.drag_stopped() {
            self.active_gestures.remove(&id);
        }
        g
    }

    /// A control's displayed value: the dragged value while a drag is in
    /// progress, otherwise the document's.
    pub(crate) fn shown(&self, id: Id, doc_value: f64) -> f64 {
        self.overrides.get(&id).copied().unwrap_or(doc_value)
    }

    pub(crate) fn remember(&mut self, id: Id, response: &Response, value: f64) {
        if response.dragged() || response.has_focus() {
            self.overrides.insert(id, value);
        } else {
            self.overrides.remove(&id);
        }
    }

    /// Shows `text` in the status line if `response` is hovered.
    pub(crate) fn hint(&mut self, response: &Response, text: &str) {
        if response.hovered() {
            self.hint = Some(text.to_owned());
        }
    }

    pub(crate) fn save(&mut self) {
        if self.session.project().path.is_some() {
            self.session.send(SessionCmd::Save(None));
        } else {
            self.open_save_as();
        }
    }

    pub(crate) fn open_save_as(&mut self) {
        let doc = self.session.doc();
        let path = self
            .session
            .project()
            .path
            .clone()
            .unwrap_or_else(|| musicer_session::default_project_path(&doc.meta.title));
        self.dialog = Some(Dialog::SaveAs {
            path: path.display().to_string(),
        });
    }

    pub(crate) fn request_dialog(&mut self, dialog: Dialog) {
        if matches!(dialog, Dialog::Open { .. }) && self.session.project().dirty {
            self.dialog = Some(Dialog::ConfirmDiscard(AfterDiscard::Open));
        } else {
            self.dialog = Some(dialog);
        }
    }

    pub(crate) fn request_new(&mut self) {
        if self.session.project().dirty {
            self.dialog = Some(Dialog::ConfirmDiscard(AfterDiscard::New));
        } else {
            self.new_project();
        }
    }

    pub(crate) fn new_project(&mut self) {
        self.release_all_live();
        self.session.send(SessionCmd::New);
        self.selected_track = None;
        self.selected_cell = None;
    }

    /// The clip the note editor shows: the selected cell's, if it is on
    /// the selected track, otherwise that track's topmost clip. Selection
    /// sync moves a cell selection on another track to that clip.
    pub(crate) fn editor_clip(&self, doc: &Document) -> Option<(Cell, SlotClip)> {
        let track = doc.track(self.selected_track?)?;
        if let Some(cell) = self.selected_cell
            && cell.track == track.id
            && let Some(slot) = doc.slot(cell.track, cell.scene)
        {
            return Some((cell, *slot));
        }
        doc.scenes
            .iter()
            .zip(&track.slots)
            .find_map(|(scene, slot)| {
                slot.map(|s| {
                    (
                        Cell {
                            track: track.id,
                            scene: scene.id,
                        },
                        s,
                    )
                })
            })
    }

    fn sync_selection(&mut self) {
        let doc = self.session.doc();
        if self.selected_track.is_none_or(|t| doc.track(t).is_none()) {
            self.selected_track = doc.tracks.front().map(|t| t.id);
        }
        // A selected cell may be empty for a moment: its clip, or even its
        // scene, is created asynchronously. Once it has existed, a removed
        // track or scene ends the selection.
        if let Some(c) = self.selected_cell {
            if doc.track(c.track).is_some() && doc.scene_index(c.scene).is_some() {
                self.cell_pending = false;
            } else if !self.cell_pending {
                self.selected_cell = None;
            }
        }
        // Selecting another track moves the cell selection to the clip the
        // editor shows, so shortcuts act on what is on screen.
        if self.selected_track != self.cell_track {
            self.cell_track = self.selected_track;
            if self.selected_cell.map(|c| c.track) != self.selected_track {
                self.selected_cell = self.editor_clip(&doc).map(|(c, _)| c);
            }
        }
        // Arm follows selection (spec §6.6.1).
        let armed: Vec<TrackId> = self.selected_track.into_iter().collect();
        if armed != self.armed {
            self.armed = armed.clone();
            self.session.send(SessionCmd::SetArmed(armed));
        }
    }

    fn update_meters(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.25);
        self.last_frame = now;
        let meters = self.session.meters();
        let mut active = false;
        for (track, slot) in &meters.tracks {
            let m = self.meters.entry(*track).or_default();
            m.update(slot.take(), dt);
            active |= m.is_active();
        }
        self.master_meter.update(meters.master.take(), dt);
        active || self.master_meter.is_active()
    }

    fn release_auditions(&mut self) {
        let now = Instant::now();
        let mut i = 0;
        while i < self.audition_offs.len() {
            if self.audition_offs[i].1 <= now {
                let (key, _) = self.audition_offs.swap_remove(i);
                if !self.keyboard.held_notes().any(|n| n == key) {
                    self.session.live(LiveEvent::NoteOff { key, at: now });
                }
            } else {
                i += 1;
            }
        }
    }

    fn take_notices(&mut self) {
        if let Some(n) = self.session.take_notices().pop() {
            self.notice = Some((n, Instant::now()));
        }
    }

    pub(crate) fn status_text(&self) -> Option<(String, bool)> {
        if let Some(h) = &self.hint {
            return Some((h.clone(), false));
        }
        match &self.notice {
            Some((n, at)) if at.elapsed() < Duration::from_secs(6) => {
                Some((n.text.clone(), n.level == NoticeLevel::Error))
            }
            _ => None,
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.session.project().dirty
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::ConfirmDiscard(AfterDiscard::Quit));
        }
    }

    pub(crate) fn quit(&mut self, ctx: &egui::Context) {
        self.allow_close = true;
        self.release_all_live();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub(crate) fn after_discard(&mut self, ctx: &egui::Context, then: AfterDiscard) {
        match then {
            AfterDiscard::New => self.new_project(),
            AfterDiscard::Open => self.dialog = Some(Dialog::open_default()),
            AfterDiscard::Quit => self.quit(ctx),
        }
    }

    pub(crate) fn open_path(&mut self, path: PathBuf) {
        self.release_all_live();
        self.session.send(SessionCmd::Open(path));
        self.selected_track = None;
        self.selected_cell = None;
    }
}

impl eframe::App for MusicerApp {
    // `logic` also runs while the window is hidden, and then `ctx.input()`
    // still holds the last shown frame's events. Keyboard input is
    // therefore handled at the top of `ui`, which only runs in a real pass.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_close(ctx);
        self.sync_selection();
        self.release_auditions();
        self.take_notices();
        let meters_active = self.update_meters();
        let playing = self
            .session
            .status()
            .playing
            .load(std::sync::atomic::Ordering::Relaxed);
        if playing || meters_active || !self.audition_offs.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        let project = self.session.project();
        let doc = self.session.doc();
        let name = project
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| doc.meta.title.clone());
        let dirty = if project.dirty { " •" } else { "" };
        let title = format!("{name}{dirty} — Musicer");
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

impl MusicerApp {
    /// One shown frame: input first, before any widget, then the views.
    pub fn frame(&mut self, ui: &mut egui::Ui) {
        self.hint = None;
        let ctx = ui.ctx().clone();
        self.handle_input(&ctx);
        self.sync_selection();
        self.menu_bar(ui);
        self.transport_bar(ui);
        self.status_line(ui);
        if self.show_keyboard {
            self.keyboard_strip(ui);
        }
        self.device_panel(ui);
        self.track_list(ui);
        self.sketch_grid(ui);
        self.note_grid(ui);
        self.dialogs(ui);
    }
}
