use musicer_model::template::{DEFAULT_INSTRUMENT, default_project, instrument_track};
use musicer_model::*;
use musicer_time::{MusicalTime, TimeSignature};
use proptest::prelude::*;

fn first_track(doc: &Document) -> TrackId {
    doc.tracks[0].id
}

fn first_clip(doc: &Document) -> ClipId {
    doc.tracks[0].clips[0].clip
}

fn first_device(doc: &Document) -> DeviceId {
    doc.tracks[0].chain[0]
}

fn note(pitch: u8, beat: i64) -> Note {
    Note {
        id: NoteId::new(),
        start: MusicalTime::beats(beat),
        length: MusicalTime::fraction(1, 16),
        pitch,
        velocity: 0.5,
        muted: false,
    }
}

#[test]
fn default_project_is_valid() {
    let doc = default_project();
    doc.validate().unwrap();
    assert_eq!(doc.tracks.len(), 1);
}

#[test]
fn edits_share_unchanged_structure() {
    let doc = default_project();
    let d2 = Command::SetTrackVolume {
        track: first_track(&doc),
        db: -3.0,
    }
    .apply(&doc)
    .unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &doc.clips[&first_clip(&doc)],
        &d2.clips[&first_clip(&doc)]
    ));
    assert!(std::sync::Arc::ptr_eq(&doc.time, &d2.time));
    assert!(!std::sync::Arc::ptr_eq(&doc.tracks[0], &d2.tracks[0]));
}

#[test]
fn notes_stay_sorted() {
    let doc = default_project();
    let clip = first_clip(&doc);
    let mut d = doc.clone();
    for (p, b) in [(60, 3), (40, 0), (72, 1), (50, 3)] {
        d = Command::AddNote {
            clip,
            note: note(p, b),
        }
        .apply(&d)
        .unwrap();
    }
    d.validate().unwrap();
    let ClipContent::Notes(notes) = &d.clips[&clip].content;
    let moved = Note {
        start: MusicalTime::beats(2),
        ..notes[0]
    };
    let d = Command::UpdateNote { clip, note: moved }.apply(&d).unwrap();
    d.validate().unwrap();
}

#[test]
fn invalid_commands_are_rejected() {
    let doc = default_project();
    let clip = first_clip(&doc);
    let bad = Note {
        pitch: 200,
        ..note(60, 0)
    };
    assert!(Command::AddNote { clip, note: bad }.apply(&doc).is_err());
    assert_eq!(
        Command::RemoveNotes {
            clip,
            notes: vec![NoteId(1)]
        }
        .apply(&doc)
        .unwrap_err(),
        CommandError::NoteNotFound
    );
    assert!(Command::SetTempo { bpm: 2000.0 }.apply(&doc).is_err());
    assert!(
        Command::SetLoop {
            region: LoopRegion {
                enabled: true,
                start: MusicalTime::beats(4),
                end: MusicalTime::ZERO
            }
        }
        .apply(&doc)
        .is_err()
    );
    // Values outside a range are clamped, not rejected.
    let d = Command::SetTrackVolume {
        track: first_track(&doc),
        db: 100.0,
    }
    .apply(&doc)
    .unwrap();
    assert_eq!(d.tracks[0].mixer.volume_db, MAX_DB);
}

#[test]
fn add_and_remove_track() {
    let doc = default_project();
    let (track, device, clip) =
        instrument_track("Bass", [1, 2, 3], DEFAULT_INSTRUMENT, MusicalTime::beats(4));
    let tid = track.id;
    let cmd = Command::AddTrack {
        track,
        devices: vec![device.clone()],
        clips: vec![clip],
        index: 99,
    };
    let d = cmd.apply(&doc).unwrap();
    d.validate().unwrap();
    assert_eq!(d.tracks.len(), 2);
    assert_eq!(cmd.apply(&d).unwrap_err(), CommandError::DuplicateId);
    let d = Command::RemoveTrack { track: tid }.apply(&d).unwrap();
    d.validate().unwrap();
    assert_eq!(d, doc);
    assert!(!d.devices.contains_key(&device.id));
}

#[test]
fn undo_redo_and_branching() {
    let mut h = History::new(default_project());
    let start = h.current().clone();
    let t = first_track(&start);
    h.apply(
        &Command::SetTrackVolume {
            track: t,
            db: -10.0,
        },
        None,
        None,
    )
    .unwrap();
    let a = h.current().clone();
    h.apply(
        &Command::SetTrackVolume {
            track: t,
            db: -20.0,
        },
        None,
        None,
    )
    .unwrap();
    assert_eq!(h.undo_label(), Some("Change track volume"));
    assert!(h.undo());
    assert_eq!(h.current(), &a);
    assert!(h.undo());
    assert_eq!(h.current(), &start);
    assert!(!h.undo());
    assert!(h.redo());
    assert_eq!(h.current(), &a);

    // New edit after undo branches; the old -20 dB state stays reachable.
    h.apply(&Command::SetTrackPan { track: t, pan: 0.5 }, None, None)
        .unwrap();
    let entries = h.entries();
    assert_eq!(entries.len(), 4);
    let old = entries
        .iter()
        .find(|e| e.label == "Change track volume" && e.parent == Some(1));
    let old = old.expect("abandoned branch kept");
    assert!(h.goto(old.index));
    assert_eq!(h.current().tracks[0].mixer.volume_db, -20.0);
}

#[test]
fn gestures_coalesce_and_no_ops_are_skipped() {
    let mut h = History::new(default_project());
    let dev = first_device(h.current());
    let g = Some(GestureId(7));
    for v in [0.1, 0.2, 0.3, 0.4] {
        h.apply(
            &Command::SetParam {
                device: dev,
                key: "gain".into(),
                value: v,
            },
            g,
            None,
        )
        .unwrap();
    }
    assert_eq!(h.len(), 2, "one gesture is one undo step");
    let changed = h
        .apply(
            &Command::SetParam {
                device: dev,
                key: "gain".into(),
                value: 0.4,
            },
            None,
            None,
        )
        .unwrap();
    assert!(!changed);
    assert_eq!(h.len(), 2);
    h.undo();
    assert!(!h.current().devices[&dev].params.contains_key("gain"));
}

#[test]
fn history_is_pruned_to_its_limit() {
    let mut h = History::with_limit(default_project(), 10);
    let t = first_track(h.current());
    for i in 0..50 {
        h.apply(
            &Command::SetTrackVolume {
                track: t,
                db: -(i as f32),
            },
            None,
            None,
        )
        .unwrap();
    }
    assert!(h.len() <= 10);
    assert_eq!(h.current().tracks[0].mixer.volume_db, -49.0);
    let mut undos = 0;
    while h.undo() {
        undos += 1;
    }
    assert_eq!(undos, 9);
}

#[test]
fn document_round_trips_through_ron() {
    let doc = default_project();
    let text = ron::ser::to_string_pretty(&doc, ron::ser::PrettyConfig::default()).unwrap();
    let back: Document = ron::from_str(&text).unwrap();
    assert_eq!(back, doc);
}

fn arb_command(doc: &Document) -> impl Strategy<Value = Command> + use<> {
    let t = first_track(doc);
    let c = first_clip(doc);
    let d = first_device(doc);
    prop_oneof![
        (40.0f64..300.0).prop_map(|bpm| Command::SetTempo { bpm }),
        (-96.0f32..6.0).prop_map(move |db| Command::SetTrackVolume { track: t, db }),
        (-1.0f32..1.0).prop_map(move |pan| Command::SetTrackPan { track: t, pan }),
        any::<bool>().prop_map(move |mute| Command::SetTrackMute { track: t, mute }),
        (0.0f32..1.0).prop_map(move |value| Command::SetParam {
            device: d,
            key: "a".into(),
            value
        }),
        (0u8..128, 0i64..16).prop_map(move |(p, b)| Command::AddNote {
            clip: c,
            note: note(p, b)
        }),
        (1u8..8).prop_map(|n| Command::SetTimeSignature {
            signature: TimeSignature {
                numerator: n,
                denominator: 4
            }
        }),
    ]
}

#[test]
fn undo_all_restores_original() {
    // Any sequence of edits, fully undone, restores the original document;
    // fully redone, it restores the final one. Commands need IDs from a
    // concrete document, so the property runs against one fixed project.
    let doc = default_project();
    let strategy = prop::collection::vec(arb_command(&doc), 1..40);
    let mut runner = proptest::test_runner::TestRunner::default();
    runner
        .run(&strategy, |cmds| {
            let mut h = History::new(doc.clone());
            for c in &cmds {
                let _ = h.apply(c, None, None);
                h.current().validate().unwrap();
            }
            let end = h.current().clone();
            while h.undo() {}
            prop_assert_eq!(&**h.current(), &doc);
            while h.redo() {}
            prop_assert_eq!(h.current(), &end);
            Ok(())
        })
        .unwrap();
}

fn effect(name: &str) -> Device {
    Device {
        id: DeviceId::new(),
        kind: DeviceKind::Builtin {
            type_id: "musicer.eq".into(),
            version: 1,
        },
        name: name.into(),
        params: Default::default(),
        enabled: true,
    }
}

#[test]
fn device_chains_can_be_edited() {
    let doc = default_project();
    let track = ChainRef::Track(first_track(&doc));
    let synth = first_device(&doc);
    let (a, b, m) = (effect("A"), effect("B"), effect("M"));
    let mut d = doc.clone();
    for (chain, dev, index) in [(track, &a, 9), (track, &b, 1), (ChainRef::Master, &m, 0)] {
        d = Command::AddDevice {
            chain,
            device: dev.clone(),
            index,
        }
        .apply(&d)
        .unwrap();
        d.validate().unwrap();
    }
    assert_eq!(d.chain(track).unwrap(), &[synth, b.id, a.id]);
    assert_eq!(d.master_chain, vec![m.id]);
    assert_eq!(d.chain_of(m.id), Some(ChainRef::Master));
    assert_eq!(
        Command::AddDevice {
            chain: track,
            device: a.clone(),
            index: 0
        }
        .apply(&d),
        Err(CommandError::DuplicateId)
    );

    d = Command::MoveDevice {
        device: a.id,
        index: 1,
    }
    .apply(&d)
    .unwrap();
    assert_eq!(d.chain(track).unwrap(), &[synth, a.id, b.id]);
    d = Command::SetDeviceEnabled {
        device: a.id,
        enabled: false,
    }
    .apply(&d)
    .unwrap();
    assert!(!d.device(a.id).unwrap().enabled);

    for id in [a.id, m.id] {
        d = Command::RemoveDevice { device: id }.apply(&d).unwrap();
        d.validate().unwrap();
        assert!(d.device(id).is_none());
    }
    assert_eq!(d.chain(track).unwrap(), &[synth, b.id]);
    assert!(d.master_chain.is_empty());
    assert_eq!(
        Command::RemoveDevice { device: a.id }.apply(&d),
        Err(CommandError::DeviceNotFound)
    );
}

#[test]
fn projects_without_a_master_chain_still_load() {
    let doc = default_project();
    let text = ron::to_string(&doc).unwrap();
    let old = text.replace(",master_chain:[]", "");
    assert_ne!(old, text);
    let back: Document = ron::from_str(&old).unwrap();
    assert_eq!(back, doc);
}
