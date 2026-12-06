use musicer_compiler::{Compiler, build_sequences};
use musicer_engine::{EngineConfig, EngineMsg, create};
use musicer_engine_api::AudioCallback;
use musicer_model::template::{DEFAULT_INSTRUMENT, default_project, instrument_track};
use musicer_model::*;
use musicer_time::MusicalTime;
use std::sync::Arc;

// The checker only exists in debug builds (assert_no_alloc's `disable_release`).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn kinds(msgs: &[EngineMsg]) -> Vec<&'static str> {
    msgs.iter()
        .map(|m| match m {
            EngineMsg::Plan(_) => "plan",
            EngineMsg::Sequences(_) => "sequences",
            EngineMsg::TimeMaps(_) => "time",
            EngineMsg::Param { .. } => "param",
            EngineMsg::SetLoop { .. } => "loop",
            _ => "other",
        })
        .collect()
}

#[test]
fn first_compile_sends_everything_then_only_differences() {
    let mut c = Compiler::new(48_000.0);
    let mut h = History::new(default_project());
    let first = c.compile(h.current());
    assert_eq!(
        kinds(&first.messages),
        ["plan", "time", "loop", "sequences"]
    );
    assert!(first.meters.is_some());

    let doc = h.current().clone();
    let t = doc.tracks[0].id;
    let dev = doc.tracks[0].chain[0];
    let clip = doc.tracks[0].clips[0].clip;

    h.apply(
        &Command::SetParam {
            device: dev,
            key: "out.level".into(),
            value: 0.1,
        },
        None,
        None,
    )
    .unwrap();
    assert_eq!(kinds(&c.compile(h.current()).messages), ["param"]);

    h.apply(&Command::SetTrackVolume { track: t, db: -3.0 }, None, None)
        .unwrap();
    assert_eq!(kinds(&c.compile(h.current()).messages), ["param"]);

    let note = Note {
        id: NoteId::new(),
        start: MusicalTime::beats(2),
        length: MusicalTime::beats(1),
        pitch: 60,
        velocity: 0.5,
        muted: false,
    };
    h.apply(&Command::AddNote { clip, note }, None, None)
        .unwrap();
    assert_eq!(kinds(&c.compile(h.current()).messages), ["sequences"]);

    h.apply(&Command::SetTempo { bpm: 97.0 }, None, None)
        .unwrap();
    assert_eq!(kinds(&c.compile(h.current()).messages), ["time"]);

    // Solo on the only track changes nothing audible; mute does.
    h.apply(
        &Command::SetTrackMute {
            track: t,
            mute: true,
        },
        None,
        None,
    )
    .unwrap();
    assert_eq!(kinds(&c.compile(h.current()).messages), ["param"]);

    let (track, device, clip2) =
        instrument_track("B", [0; 3], DEFAULT_INSTRUMENT, MusicalTime::beats(4));
    h.apply(
        &Command::AddTrack {
            track,
            devices: vec![device],
            clips: vec![clip2],
            index: 1,
        },
        None,
        None,
    )
    .unwrap();
    let out = c.compile(h.current());
    assert_eq!(kinds(&out.messages), ["plan", "sequences"]);
    assert_eq!(out.meters.unwrap().tracks.len(), 2);

    // Undo across a structural change still lands on correct values.
    h.undo();
    h.undo();
    let out = c.compile(h.current());
    assert_eq!(kinds(&out.messages), ["plan", "sequences", "param"]);
}

#[test]
fn looped_clips_repeat_and_are_cut_at_the_instance_end() {
    let mut doc = default_project();
    let mut track = (*doc.tracks[0]).clone();
    track.clips[0].length = MusicalTime::beats(10); // 2.5 loops of a 4-beat clip
    let clip_id = track.clips[0].clip;
    let mut clip = (*doc.clips[&clip_id]).clone();
    clip.length = MusicalTime::beats(4);
    let ClipContent::Notes(notes) = &mut clip.content;
    notes.clear();
    notes.push(Note {
        id: NoteId(1),
        start: MusicalTime::beats(1),
        length: MusicalTime::beats(2),
        pitch: 60,
        velocity: 1.0,
        muted: false,
    });
    notes.push(Note {
        id: NoteId(2),
        muted: true,
        ..notes[0]
    });
    doc.tracks.set(0, Arc::new(track));
    doc.clips.insert(clip_id, Arc::new(clip));

    let seqs = build_sequences(&doc);
    let starts: Vec<f64> = seqs.tracks[0]
        .notes
        .iter()
        .map(|n| n.start.as_beats_f64())
        .collect();
    assert_eq!(
        starts,
        [1.0, 5.0, 9.0],
        "muted note skipped, three iterations"
    );
    assert_eq!(
        seqs.tracks[0].notes[2].end,
        MusicalTime::beats(10),
        "cut at instance end"
    );
    let ids: std::collections::HashSet<u32> = seqs.tracks[0].notes.iter().map(|n| n.id).collect();
    assert_eq!(ids.len(), 3);
    assert!(ids.iter().all(|id| id & 0x8000_0000 == 0));
}

#[test]
fn compiled_project_plays_through_the_engine() {
    let doc = Arc::new(default_project());
    let mut engine = create(EngineConfig::new(48_000.0));
    let mut c = Compiler::new(48_000.0);
    for m in c.compile(&doc).messages {
        engine.handle.send(m);
    }
    engine.handle.send(EngineMsg::Play);
    let mut l = vec![0.0f32; 512];
    let mut r = vec![0.0f32; 512];
    let mut peak = 0.0f32;
    for _ in 0..100 {
        let mut outs: [&mut [f32]; 2] = [&mut l, &mut r];
        engine.audio.process(&mut outs);
        peak = l.iter().chain(r.iter()).fold(peak, |m, s| m.max(s.abs()));
    }
    assert!(
        peak > 0.01 && peak < 1.0,
        "default project plays at a sane level: {peak}"
    );
}

fn effect(type_id: &str, params: &[(&str, f32)]) -> Device {
    Device {
        id: DeviceId::new(),
        kind: DeviceKind::Builtin {
            type_id: type_id.into(),
            version: 1,
        },
        name: type_id.into(),
        params: params.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        enabled: true,
    }
}

/// Peak output of the engine over one second of playback.
fn play_peak(doc: &Arc<Document>) -> f32 {
    let mut engine = create(EngineConfig::new(48_000.0));
    let mut c = Compiler::new(48_000.0);
    for m in c.compile(doc).messages {
        engine.handle.send(m);
    }
    engine.handle.send(EngineMsg::Play);
    let mut l = vec![0.0f32; 480];
    let mut r = vec![0.0f32; 480];
    let mut peak = 0.0f32;
    for _ in 0..100 {
        let mut outs: [&mut [f32]; 2] = [&mut l, &mut r];
        engine.audio.process(&mut outs);
        peak = l.iter().chain(r.iter()).fold(peak, |m, s| m.max(s.abs()));
    }
    peak
}

#[test]
fn track_and_master_effects_process_the_audio() {
    let mut h = History::new(default_project());
    let track = ChainRef::Track(h.current().tracks[0].id);
    let plain = play_peak(h.current());
    // Utility gain 0 (normalized) is -36 dB.
    let quiet = effect("musicer.utility", &[("gain", 0.0)]);
    let quiet_id = quiet.id;
    h.apply(
        &Command::AddDevice {
            chain: track,
            device: quiet,
            index: 1,
        },
        None,
        None,
    )
    .unwrap();
    let on_track = play_peak(h.current());
    assert!(
        (on_track / plain - 0.0158).abs() < 0.005,
        "{plain} {on_track}"
    );

    // Effects before the instrument hear nothing, and never get notes.
    h.apply(
        &Command::MoveDevice {
            device: quiet_id,
            index: 0,
        },
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        build_sequences(h.current()).tracks[0].target,
        musicer_compiler::device_key(h.current().tracks[0].chain[1])
    );
    assert!((play_peak(h.current()) / plain - 1.0).abs() < 0.01);

    let master = effect("musicer.utility", &[("gain", 0.0)]);
    h.apply(
        &Command::AddDevice {
            chain: ChainRef::Master,
            device: master.clone(),
            index: 0,
        },
        None,
        None,
    )
    .unwrap();
    assert!((play_peak(h.current()) / plain - 0.0158).abs() < 0.005);

    // A bypassed device passes audio through.
    h.apply(
        &Command::SetDeviceEnabled {
            device: master.id,
            enabled: false,
        },
        None,
        None,
    )
    .unwrap();
    assert!((play_peak(h.current()) / plain - 1.0).abs() < 0.01);
}

#[test]
fn chain_edits_rebuild_the_plan_and_keep_parameters_live() {
    let mut c = Compiler::new(48_000.0);
    let mut h = History::new(default_project());
    c.compile(h.current());
    let rev = effect("musicer.reverb", &[]);
    h.apply(
        &Command::AddDevice {
            chain: ChainRef::Master,
            device: rev.clone(),
            index: 0,
        },
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        kinds(&c.compile(h.current()).messages),
        ["plan", "sequences"]
    );
    h.apply(
        &Command::SetParam {
            device: rev.id,
            key: "out.mix".into(),
            value: 0.8,
        },
        None,
        None,
    )
    .unwrap();
    assert_eq!(kinds(&c.compile(h.current()).messages), ["param"]);
}
