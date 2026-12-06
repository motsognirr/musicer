//! End-to-end session tests on the null audio backend.

use musicer_model::Command;
use musicer_session::musicer_audio::{AudioPrefs, BackendChoice, BackendKind};
use musicer_session::{Session, SessionCmd, SessionConfig};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn start(project: Option<std::path::PathBuf>) -> Session {
    Session::start(SessionConfig {
        backend: BackendChoice::Only(BackendKind::Null),
        audio: AudioPrefs::default(),
        project,
    })
    .unwrap()
}

fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !cond() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn edit_undo_play_save_and_reopen() {
    let s = start(None);
    let doc = s.doc();
    let track = doc.tracks[0].id;
    assert!(!s.project().dirty);

    s.edit(Command::SetTrackVolume { track, db: -20.0 });
    wait_for("edit", || s.doc().tracks[0].mixer.volume_db == -20.0);
    assert!(s.project().dirty);
    assert_eq!(s.history().undo.as_deref(), Some("Change track volume"));

    s.send(SessionCmd::Undo);
    wait_for("undo", || {
        s.doc().tracks[0].mixer.volume_db == doc.tracks[0].mixer.volume_db
    });
    assert!(
        !s.project().dirty,
        "undoing back to the saved state is clean"
    );
    s.send(SessionCmd::Redo);
    wait_for("redo", || s.doc().tracks[0].mixer.volume_db == -20.0);

    s.send(SessionCmd::Play);
    wait_for("playhead to move", || {
        s.status().position_ticks.load(Ordering::Relaxed) > 0
    });
    s.send(SessionCmd::Stop);
    wait_for("stop", || !s.status().playing.load(Ordering::Relaxed));

    let dir = std::env::temp_dir().join(format!("musicer-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("Song.musicer");
    s.send(SessionCmd::Save(Some(path.clone())));
    wait_for("save", || {
        s.project().path.as_deref() == Some(path.as_path()) && !s.project().dirty
    });
    let saved = s.doc();
    drop(s);

    let s2 = start(Some(path));
    assert_eq!(*s2.doc(), *saved);
}

#[test]
fn invalid_edits_become_notices_not_crashes() {
    let s = start(None);
    s.edit(Command::SetTempo { bpm: 5000.0 });
    wait_for("notice", || {
        let n = s.take_notices();
        !n.is_empty() && n[0].text.contains("tempo")
    });
    assert_eq!(
        s.doc().time.tempo.bpm_at(musicer_time::MusicalTime::ZERO),
        120.0
    );
}

#[test]
fn the_first_scene_is_cued_and_scenes_launch_and_stop() {
    let s = start(None);
    let doc = s.doc();
    let track = doc.tracks[0].id;
    let first = doc.tracks[0].slots[0].unwrap().id.0;
    let status = s.meters().launch[&track].clone();
    wait_for("cue", || status.playing() == Some(first));
    assert!(!s.status().playing.load(Ordering::Relaxed));

    // An empty scene stops the track; launching starts the transport.
    s.send(SessionCmd::LaunchScene(doc.scenes[1].id));
    wait_for("transport", || s.status().playing.load(Ordering::Relaxed));
    wait_for("stop at the bar", || status.playing().is_none());

    s.send(SessionCmd::LaunchSlot {
        track,
        scene: doc.scenes[0].id,
    });
    wait_for("relaunch", || status.playing() == Some(first));
    s.send(SessionCmd::StopAllClips);
    wait_for("stop all", || status.playing().is_none());

    // A launch right after Stop, before the engine has stopped, starts the
    // transport again rather than trusting its stale "playing" flag.
    s.send(SessionCmd::Stop);
    s.send(SessionCmd::LaunchSlot {
        track,
        scene: doc.scenes[0].id,
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(s.status().playing.load(Ordering::Relaxed));
    // The same with the launch in a later batch than the Stop.
    s.send(SessionCmd::Stop);
    std::thread::sleep(Duration::from_millis(1));
    s.send(SessionCmd::LaunchSlot {
        track,
        scene: doc.scenes[0].id,
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(s.status().playing.load(Ordering::Relaxed));
    s.send(SessionCmd::Stop);
}
