//! Headless frames: the real UI code, driven with synthetic input, on the
//! null audio backend.

use crate::app::{Dialog, MusicerApp};
use egui::{Event, Key, Modifiers, RawInput, Rect, pos2};
use musicer_audio::{AudioPrefs, BackendChoice, BackendKind};
use musicer_session::{Session, SessionConfig};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

struct Harness {
    ctx: egui::Context,
    app: MusicerApp,
}

impl Harness {
    fn new() -> Self {
        let session = Session::start(SessionConfig {
            backend: BackendChoice::Only(BackendKind::Null),
            audio: AudioPrefs::default(),
            project: None,
        })
        .expect("null backend starts");
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut h = Self {
            ctx,
            app: MusicerApp::new(session),
        };
        h.frame(Vec::new(), Modifiers::NONE);
        h
    }

    fn frame(&mut self, mut events: Vec<Event>, modifiers: Modifiers) {
        events.insert(0, Event::ModifiersChanged(modifiers));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1280.0, 800.0))),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let out = self.ctx.run_ui(input, |ui| app.frame(ui));
        out.drop_without_applying_deltas();
    }

    fn key(&mut self, key: Key, pressed: bool, modifiers: Modifiers) {
        let ev = Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame(vec![ev], modifiers);
    }

    fn tap(&mut self, key: Key, modifiers: Modifiers) {
        self.key(key, true, modifiers);
        self.key(key, false, modifiers);
    }

    /// Runs frames until `cond` holds (the model thread is asynchronous).
    fn wait_for(&mut self, what: &str, mut cond: impl FnMut(&MusicerApp) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !cond(&self.app) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.frame(Vec::new(), Modifiers::NONE);
        }
    }
}

#[test]
fn note_keys_play_and_release() {
    let mut h = Harness::new();
    assert!(h.app.play_mode, "play mode is on by default");
    h.key(Key::Z, true, Modifiers::NONE);
    assert_eq!(h.app.keyboard.held_notes().collect::<Vec<_>>(), vec![48]);
    h.key(Key::Q, true, Modifiers::NONE);
    assert!(h.app.keyboard.held_notes().any(|n| n == 60));
    h.key(Key::Z, false, Modifiers::NONE);
    h.key(Key::Q, false, Modifiers::NONE);
    assert_eq!(h.app.keyboard.held_notes().count(), 0);

    // Octave up moves the Z row to C4.
    h.tap(Key::ArrowRight, Modifiers::NONE);
    h.key(Key::Z, true, Modifiers::NONE);
    assert_eq!(h.app.keyboard.held_notes().collect::<Vec<_>>(), vec![60]);
    // Leaving play mode releases everything.
    h.tap(Key::Backtick, Modifiers::NONE);
    assert!(!h.app.play_mode);
    assert_eq!(h.app.keyboard.held_notes().count(), 0);
}

#[test]
fn space_toggles_transport() {
    let mut h = Harness::new();
    h.tap(Key::Space, Modifiers::NONE);
    h.wait_for("playback to start", |a| {
        a.session.status().playing.load(Ordering::Relaxed)
    });
    h.tap(Key::Space, Modifiers::NONE);
    h.wait_for("playback to stop", |a| {
        !a.session.status().playing.load(Ordering::Relaxed)
    });
}

#[test]
fn shortcuts_edit_and_undo() {
    let mut h = Harness::new();
    let looping = h.app.session.doc().loop_region.enabled;
    // In play mode single-key shortcuts need Alt; L alone is a note.
    h.tap(Key::L, Modifiers::ALT);
    h.wait_for("loop toggle", |a| {
        a.session.doc().loop_region.enabled != looping
    });
    h.tap(Key::Z, Modifiers::COMMAND);
    h.wait_for("undo", |a| a.session.doc().loop_region.enabled == looping);
    h.tap(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    h.wait_for("redo", |a| a.session.doc().loop_region.enabled != looping);

    // Outside play mode the plain key works.
    h.tap(Key::Backtick, Modifiers::NONE);
    h.tap(Key::L, Modifiers::NONE);
    h.wait_for("loop toggle back", |a| {
        a.session.doc().loop_region.enabled == looping
    });
}

#[test]
fn keys_do_nothing_while_a_dialog_is_open() {
    let mut h = Harness::new();
    h.app.dialog = Some(Dialog::Shortcuts);
    h.key(Key::Z, true, Modifiers::NONE);
    assert_eq!(h.app.keyboard.held_notes().count(), 0);
    h.tap(Key::Escape, Modifiers::NONE);
    assert!(h.app.dialog.is_none(), "Escape closes the dialog");
}

#[test]
fn every_view_renders() {
    let mut h = Harness::new();
    for dialog in [
        Dialog::Shortcuts,
        Dialog::SaveAs {
            path: "/tmp/x.musicer".into(),
        },
        Dialog::Open {
            path: "/tmp/".into(),
        },
        Dialog::ConfirmDiscard(crate::app::AfterDiscard::New),
        Dialog::Rename {
            what: crate::app::Rename::Scene(h.app.session.doc().scenes[0].id),
            name: "Verse".into(),
        },
    ] {
        h.app.dialog = Some(dialog);
        h.frame(Vec::new(), Modifiers::NONE);
        h.frame(Vec::new(), Modifiers::NONE);
    }
    h.app.dialog = None;
    h.app.show_keyboard = false;
    h.frame(Vec::new(), Modifiers::NONE);
    h.app.selected_track = None;
    h.frame(Vec::new(), Modifiers::NONE);
}

#[test]
fn every_effect_renders_on_tracks_and_the_master() {
    use musicer_model::{ChainRef, Command};
    let mut h = Harness::new();
    let track = h.app.session.doc().tracks[0].id;
    let effects: Vec<_> = musicer_devices::descriptors()
        .iter()
        .filter(|d| d.role == musicer_engine_api::DeviceRole::Effect)
        .collect();
    for (i, desc) in effects.iter().enumerate() {
        for chain in [ChainRef::Track(track), ChainRef::Master] {
            h.app.session.edit(Command::AddDevice {
                chain,
                device: crate::device_view::new_device(desc),
                index: i + 1,
            });
        }
    }
    let n = effects.len();
    h.wait_for("effects to be added", |a| {
        a.session.doc().master_chain.len() == n
    });
    for master in [false, true] {
        h.app.show_master = master;
        h.frame(Vec::new(), Modifiers::NONE);
        h.frame(Vec::new(), Modifiers::NONE);
    }
    // Removing one leaves the rest.
    let first = h.app.session.doc().master_chain[0];
    h.app.session.edit(Command::RemoveDevice { device: first });
    h.wait_for("removal", |a| a.session.doc().master_chain.len() == n - 1);
    h.frame(Vec::new(), Modifiers::NONE);
}

#[test]
fn grid_clips_are_created_launched_duplicated_and_deleted() {
    use crate::sketch::Cell;
    let mut h = Harness::new();
    let doc = h.app.session.doc();
    let track = doc.tracks[0].id;
    let cell = Cell {
        track,
        scene: doc.scenes[2].id,
    };
    h.app.create_clip(cell);
    h.wait_for("the clip", |a| {
        a.session.doc().slot(track, cell.scene).is_some()
    });
    let d = h.app.session.doc();
    assert_eq!(
        h.app.editor_clip(&d).map(|e| e.0),
        Some(cell),
        "the editor follows"
    );

    // Ctrl+D copies it into the next empty cell and selects the copy.
    h.tap(Key::D, Modifiers::COMMAND);
    h.wait_for("the copy", |a| a.session.doc().tracks[0].slots[3].is_some());
    let copy = h.app.session.doc().tracks[0].slots[3].unwrap();
    assert_eq!(h.app.selected_cell.map(|c| c.scene), Some(doc.scenes[3].id));
    assert_ne!(
        copy.clip,
        h.app.session.doc().tracks[0].slots[2].unwrap().clip
    );

    // Enter launches the selected clip and starts the transport.
    let status = h.app.launch_status(track).unwrap();
    h.tap(Key::Enter, Modifiers::NONE);
    h.wait_for("playback", |a| {
        a.session.status().playing.load(Ordering::Relaxed)
    });
    h.wait_for("the launch", |_| {
        status.queued() == Some(copy.id.0) || status.playing() == Some(copy.id.0)
    });
    // The grid draws playing and queued states.
    h.frame(Vec::new(), Modifiers::NONE);

    // Delete removes it.
    h.tap(Key::Delete, Modifiers::NONE);
    h.wait_for("deletion", |a| a.session.doc().tracks[0].slots[3].is_none());
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.app.selected_cell, None);
    h.tap(Key::Space, Modifiers::NONE);
}

#[test]
fn duplicating_into_a_new_scene_keeps_the_selection() {
    use crate::sketch::Cell;
    let mut h = Harness::new();
    let doc = h.app.session.doc();
    let track = doc.tracks[0].id;
    let last = doc.scenes.len() - 1;
    let cell = Cell {
        track,
        scene: doc.scenes[last].id,
    };
    h.app.create_clip(cell);
    h.wait_for("the clip", |a| {
        a.session.doc().slot(track, cell.scene).is_some()
    });
    h.app.select_cell(cell);
    // No empty cell below the last scene: the copy goes into a new one,
    // which the frames right after Ctrl+D don't see yet.
    h.tap(Key::D, Modifiers::COMMAND);
    h.frame(Vec::new(), Modifiers::NONE);
    h.wait_for("the new scene", |a| {
        a.session.doc().scenes.len() == last + 2
    });
    h.frame(Vec::new(), Modifiers::NONE);
    let d = h.app.session.doc();
    let copy = Cell {
        track,
        scene: d.scenes[last + 1].id,
    };
    assert_eq!(h.app.selected_cell, Some(copy));
    assert_eq!(h.app.editor_clip(&d).map(|e| e.0), Some(copy));

    // The same without the race: a scene the document doesn't have yet
    // keeps its selection, and one that existed ends it when removed.
    let soon = Cell {
        track,
        scene: musicer_model::SceneId::new(),
    };
    h.app.select_cell(soon);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.app.selected_cell, Some(soon));
    h.app.select_cell(copy);
    h.frame(Vec::new(), Modifiers::NONE);
    h.app
        .session
        .edit(musicer_model::Command::RemoveScene { scene: copy.scene });
    h.wait_for("the removal", |a| {
        a.session.doc().scene_index(copy.scene).is_none()
    });
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.app.selected_cell, None);
}

#[test]
fn a_new_track_starts_with_empty_cells() {
    let mut h = Harness::new();
    let doc = h.app.session.doc();
    let (track, device) = musicer_model::template::instrument_track(
        "Bass",
        [1, 2, 3],
        musicer_model::template::DEFAULT_INSTRUMENT,
        doc.scenes.len(),
    );
    let id = track.id;
    h.app.session.edit(musicer_model::Command::AddTrack {
        track,
        devices: vec![device],
        clips: vec![],
        index: 1,
    });
    h.wait_for("the track", |a| a.session.doc().track(id).is_some());
    let first = crate::sketch::Cell {
        track: doc.tracks[0].id,
        scene: doc.scenes[0].id,
    };
    h.app.select_cell(first);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.app.selected_cell, Some(first));

    // Selecting the empty track drops the cell selection, so Delete can't
    // remove a clip the editor doesn't show.
    h.app.selected_track = Some(id);
    h.frame(Vec::new(), Modifiers::NONE);
    let d = h.app.session.doc();
    assert!(h.app.editor_clip(&d).is_none(), "nothing to edit yet");
    assert_eq!(h.app.selected_cell, None);
    h.tap(Key::Delete, Modifiers::NONE);
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(h.app.session.doc().slot(first.track, first.scene).is_some());

    // Back on the first track, the cell selection follows the editor.
    h.app.selected_track = Some(first.track);
    h.frame(Vec::new(), Modifiers::NONE);
    let d = h.app.session.doc();
    assert_eq!(h.app.editor_clip(&d).map(|e| e.0), Some(first));
    assert_eq!(h.app.selected_cell, Some(first));
}
