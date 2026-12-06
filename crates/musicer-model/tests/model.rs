use musicer_model::template::{
    DEFAULT_INSTRUMENT, DEFAULT_SCENES, default_project, empty_clip, instrument_track,
};
use musicer_model::*;
use musicer_time::{MusicalTime, TimeSignature};
use proptest::prelude::*;

fn first_track(doc: &Document) -> TrackId {
    doc.tracks[0].id
}

fn first_clip(doc: &Document) -> ClipId {
    doc.tracks[0].slots[0].unwrap().clip
}

fn scene(doc: &Document, i: usize) -> SceneId {
    doc.scenes[i].id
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
    let (mut track, device) = instrument_track("Bass", [1, 2, 3], DEFAULT_INSTRUMENT, 2);
    let clip = empty_clip("Bass", MusicalTime::beats(4));
    track.slots[1] = Some(SlotClip::new(clip.id));
    let tid = track.id;
    let cmd = Command::AddTrack {
        track,
        devices: vec![device.clone()],
        clips: vec![clip.clone()],
        index: 99,
    };
    let d = cmd.apply(&doc).unwrap();
    d.validate().unwrap();
    assert_eq!(d.tracks.len(), 2);
    assert_eq!(
        d.tracks[1].slots.len(),
        DEFAULT_SCENES,
        "padded to the scenes"
    );
    assert_eq!(cmd.apply(&d).unwrap_err(), CommandError::DuplicateId);
    let d = Command::RemoveTrack { track: tid }.apply(&d).unwrap();
    d.validate().unwrap();
    assert_eq!(d, doc);
    assert!(!d.devices.contains_key(&device.id));
    assert!(!d.clips.contains_key(&clip.id), "its grid clips go with it");
}

#[test]
fn grid_cells_create_move_and_delete_clips() {
    let doc = default_project();
    let t = first_track(&doc);
    let (s0, s2) = (scene(&doc, 0), scene(&doc, 2));
    let clip = empty_clip("New", MusicalTime::beats(4));
    let slot = SlotClip::new(clip.id);
    let d = Command::SetSlot {
        track: t,
        scene: s2,
        slot: Some(slot),
        clip: Some(clip.clone()),
    }
    .apply(&doc)
    .unwrap();
    d.validate().unwrap();
    assert_eq!(d.slot(t, s2), Some(&slot));

    // Moving onto an occupied cell replaces it; the replaced content goes.
    let old = first_clip(&d);
    let d = Command::MoveSlot {
        track: t,
        scene: s2,
        to_track: t,
        to_scene: s0,
    }
    .apply(&d)
    .unwrap();
    d.validate().unwrap();
    assert_eq!(d.slot(t, s0), Some(&slot));
    assert_eq!(d.slot(t, s2), None);
    assert!(!d.clips.contains_key(&old));

    // An empty cell can't be moved; deleting removes the content.
    assert_eq!(
        Command::MoveSlot {
            track: t,
            scene: s2,
            to_track: t,
            to_scene: s0
        }
        .apply(&d)
        .unwrap_err(),
        CommandError::EmptySlot
    );
    let d = Command::SetSlot {
        track: t,
        scene: s0,
        slot: None,
        clip: None,
    }
    .apply(&d)
    .unwrap();
    d.validate().unwrap();
    assert!(d.clips.is_empty());
}

#[test]
fn linked_cells_share_content_until_the_last_one_goes() {
    let doc = default_project();
    let t = first_track(&doc);
    let clip = first_clip(&doc);
    let d = Command::SetSlot {
        track: t,
        scene: scene(&doc, 1),
        slot: Some(SlotClip::new(clip)),
        clip: None,
    }
    .apply(&doc)
    .unwrap();
    let d = Command::SetSlot {
        track: t,
        scene: scene(&doc, 0),
        slot: None,
        clip: None,
    }
    .apply(&d)
    .unwrap();
    assert!(d.clips.contains_key(&clip), "still used by scene 2");
    let d = Command::RemoveScene {
        scene: scene(&doc, 1),
    }
    .apply(&d)
    .unwrap();
    d.validate().unwrap();
    assert!(!d.clips.contains_key(&clip));
    assert_eq!(d.scenes.len(), DEFAULT_SCENES - 1);
    assert_eq!(d.tracks[0].slots.len(), DEFAULT_SCENES - 1);
}

#[test]
fn add_scene_inserts_a_row_with_its_clips() {
    let doc = default_project();
    let t = first_track(&doc);
    let copy = doc.clips[&first_clip(&doc)].duplicate();
    let slot = SlotClip::new(copy.id);
    let new = Scene::new("Chorus");
    let d = Command::AddScene {
        scene: new.clone(),
        index: 1,
        slots: vec![(t, slot)],
        clips: vec![copy.clone()],
    }
    .apply(&doc)
    .unwrap();
    d.validate().unwrap();
    assert_eq!(d.scenes[1].name, "Chorus");
    assert_eq!(d.tracks[0].slots[1], Some(slot));
    assert_eq!(d.tracks[0].slots.len(), DEFAULT_SCENES + 1);
    // The copy has its own IDs.
    let ClipContent::Notes(a) = &doc.clips[&first_clip(&doc)].content;
    let ClipContent::Notes(b) = &d.clips[&copy.id].content;
    assert_eq!(a.len(), b.len());
    assert!(
        a.iter()
            .zip(b)
            .all(|(x, y)| x.id != y.id && x.pitch == y.pitch)
    );

    let renamed = Command::RenameScene {
        scene: new.id,
        name: "Verse".into(),
    }
    .apply(&d)
    .unwrap();
    assert_eq!(renamed.scenes[1].name, "Verse");
}

#[test]
fn launch_settings_are_checked() {
    let doc = default_project();
    let t = first_track(&doc);
    let s0 = scene(&doc, 0);
    let mut launch = LaunchSettings {
        quantize: Some(LaunchQuantize::Quarter),
        follow: Some(FollowAction {
            action: FollowKind::Random,
            after_loops: 2,
            chance: 0.5,
        }),
    };
    let d = Command::SetLaunchSettings {
        track: t,
        scene: s0,
        launch,
    }
    .apply(&doc)
    .unwrap();
    assert_eq!(d.slot(t, s0).unwrap().launch, launch);
    launch.follow.as_mut().unwrap().after_loops = 0;
    assert!(
        Command::SetLaunchSettings {
            track: t,
            scene: s0,
            launch
        }
        .apply(&doc)
        .is_err()
    );
    assert_eq!(
        Command::SetLaunchSettings {
            track: t,
            scene: scene(&doc, 3),
            launch: LaunchSettings::default()
        }
        .apply(&doc)
        .unwrap_err(),
        CommandError::EmptySlot
    );
    let d = Command::SetLaunchQuantize {
        quantize: LaunchQuantize::TwoBars,
    }
    .apply(&doc)
    .unwrap();
    assert_eq!(
        d.launch_quantize.grid(TimeSignature::FOUR_FOUR),
        MusicalTime::beats(8)
    );
}

#[test]
fn grid_clip_ids_must_be_unique() {
    let doc = default_project();
    let original = doc.tracks[0].slots[0].unwrap();
    let mut d = doc.clone();
    let mut t = (*d.tracks[0]).clone();
    t.slots[1] = Some(original);
    d.tracks.set(0, std::sync::Arc::new(t));
    assert_eq!(
        d.validate(),
        Err(ValidationError::DuplicateSlot(original.id.0))
    );
}

#[test]
fn add_scene_rejects_duplicate_ids() {
    let doc = default_project();
    let t = first_track(&doc);
    let clip = empty_clip("x", MusicalTime::beats(4));
    let twice = Command::AddScene {
        scene: Scene::new("x"),
        index: 1,
        slots: vec![(t, SlotClip::new(clip.id))],
        clips: vec![clip.clone(), clip.clone()],
    };
    assert_eq!(twice.apply(&doc).unwrap_err(), CommandError::DuplicateId);
    let reused = Command::AddScene {
        scene: Scene::new("x"),
        index: 1,
        slots: vec![(t, doc.tracks[0].slots[0].unwrap())],
        clips: vec![],
    };
    assert_eq!(reused.apply(&doc).unwrap_err(), CommandError::DuplicateId);
}

#[test]
fn add_track_rejects_duplicate_ids() {
    let doc = default_project();
    let (mut track, device) = instrument_track("x", [1, 2, 3], DEFAULT_INSTRUMENT, 1);
    track.slots[0] = doc.tracks[0].slots[0];
    let reused = Command::AddTrack {
        track,
        devices: vec![device],
        clips: vec![],
        index: 1,
    };
    assert_eq!(reused.apply(&doc).unwrap_err(), CommandError::DuplicateId);
    let (track, device) = instrument_track("x", [1, 2, 3], DEFAULT_INSTRUMENT, 1);
    let twice = Command::AddTrack {
        track,
        devices: vec![device.clone(), device],
        clips: vec![],
        index: 1,
    };
    assert_eq!(twice.apply(&doc).unwrap_err(), CommandError::DuplicateId);
}

#[test]
fn duplicated_clips_keep_their_notes_sorted() {
    let mut clip = empty_clip("x", MusicalTime::beats(4));
    let ClipContent::Notes(notes) = &mut clip.content;
    // Same start and pitch: only the IDs order them.
    for _ in 0..16 {
        notes.push(note(60, 0));
    }
    notes.sort_by_key(|n| n.id);
    for _ in 0..8 {
        let copy = clip.duplicate();
        let ClipContent::Notes(n) = &copy.content;
        assert!(n.windows(2).all(|w| w[0].id < w[1].id));
    }
}

#[test]
fn m0_timeline_clips_move_into_the_first_scene() {
    let mut doc = default_project();
    let clip = first_clip(&doc);
    doc.scenes = imbl::Vector::new();
    let mut t = (*doc.tracks[0]).clone();
    t.slots.clear();
    t.clips = vec![ClipInstance {
        id: ClipInstanceId::new(),
        clip,
        start: MusicalTime::ZERO,
        length: MusicalTime::beats(16),
        offset: MusicalTime::ZERO,
        looped: true,
    }];
    doc.tracks.set(0, std::sync::Arc::new(t));
    let d = musicer_model::migrate::timeline_to_scenes(doc);
    d.validate().unwrap();
    assert_eq!(d.scenes.len(), DEFAULT_SCENES);
    assert_eq!(d.tracks[0].slots[0].unwrap().clip, clip);
    assert!(d.tracks[0].clips.is_empty());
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
