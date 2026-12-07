//! Sketch-grid launching, checked to the sample with an event-recording
//! instrument. The allocation checker is installed, as in `engine.rs`.

use musicer_engine::internal::TrackMixer;
use musicer_engine::*;
use musicer_engine_api::*;
use musicer_time::{MusicalTime, TempoMap, TimeSignature, TimeSignatureMap};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: f64 = 48_000.0;
/// One beat at 120 BPM.
const BEAT: u64 = 24_000;
const BAR: u64 = 4 * BEAT;
const SYNTH: NodeKey = NodeKey::Device(1);
const TRACK: u64 = 7;
const A: u64 = 100;
const B: u64 = 200;

type Log = Arc<Mutex<Vec<(u64, EventKind)>>>;

/// Records note events with their absolute sample position.
struct Recorder {
    log: Log,
    pos: u64,
}

impl Processor for Recorder {
    fn activate(&mut self, _: &ProcessConfig) {}
    fn set_param(&mut self, _: u32, _: f32) {}
    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        let mut log = self.log.lock().unwrap();
        for e in ctx.events {
            if matches!(e.kind, EventKind::NoteOn { .. } | EventKind::NoteOff { .. })
                && log.len() < log.capacity()
            {
                log.push((self.pos + e.offset as u64, e.kind));
            }
        }
        self.pos += ctx.frames as u64;
        ProcessStatus::Continue
    }
}

struct Rig {
    e: Engine,
    log: Log,
    status: Arc<LaunchStatus>,
}

fn beats(b: f64) -> MusicalTime {
    MusicalTime::from_beats_f64(b)
}

fn slot(
    id: u64,
    length_beats: f64,
    notes: &[(f64, f64, u8)],
    follow: Option<Follow>,
) -> LauncherSlot {
    LauncherSlot {
        id,
        length: beats(length_beats),
        notes: notes
            .iter()
            .enumerate()
            .map(|(i, &(start, len, key))| ClipNote {
                start: beats(start),
                end: beats((start + len).min(length_beats)),
                key,
                velocity: 1.0,
                id: i as u64 + 1,
            })
            .collect(),
        follow,
    }
}

impl Rig {
    fn new() -> Self {
        let mut e = create(EngineConfig::new(SR));
        let log: Log = Arc::new(Mutex::new(Vec::with_capacity(4096)));
        let cfg = ProcessConfig {
            sample_rate: SR,
            max_block: MAX_BLOCK,
        };
        let mut master = TrackMixer::new(Arc::new(MeterSlot::default()), 0.0, 0.0, false);
        master.activate(&cfg);
        let nodes = vec![
            Node::new(
                SYNTH,
                Box::new(Recorder {
                    log: log.clone(),
                    pos: 0,
                }),
                vec![],
            ),
            Node::new(NodeKey::Master, Box::new(master), vec![0]),
        ];
        e.handle.send(EngineMsg::Plan(Box::new(
            RenderPlan::new(nodes, 1).unwrap(),
        )));
        e.handle.send(EngineMsg::TimeMaps(Box::new(TimeMaps {
            tempo: TempoMap::constant(120.0).unwrap(),
            signature: TimeSignatureMap::constant(TimeSignature::FOUR_FOUR),
        })));
        Self {
            e,
            log,
            status: Arc::new(LaunchStatus::default()),
        }
    }

    fn grid(&mut self, slots: Vec<Option<LauncherSlot>>) {
        self.e
            .handle
            .send(EngineMsg::Launcher(Box::new(Launcher::new(vec![
                LauncherTrack::new(TRACK, Some(SYNTH), slots, self.status.clone()),
            ]))));
    }

    fn launch(&mut self, slot: Option<u64>, quantize_beats: i64) {
        self.e.handle.send(EngineMsg::Launch {
            track: TRACK,
            slot,
            quantize: MusicalTime::beats(quantize_beats),
        });
    }

    fn render(&mut self, frames: usize) {
        // Not a divisor of a beat, so events land mid-block.
        self.render_in(frames, 300);
    }

    fn render_in(&mut self, frames: usize, block: usize) {
        let mut l = vec![0.0f32; block];
        let mut r = vec![0.0f32; block];
        let mut done = 0;
        while done < frames {
            let n = block.min(frames - done);
            let mut outs: [&mut [f32]; 2] = [&mut l[..n], &mut r[..n]];
            self.e.audio.process(&mut outs);
            done += n;
        }
    }

    fn ons(&self) -> Vec<(u64, u8)> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(at, k)| match k {
                EventKind::NoteOn { key, .. } => Some((*at, *key)),
                _ => None,
            })
            .collect()
    }

    fn offs(&self) -> Vec<(u64, u8)> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(at, k)| match k {
                EventKind::NoteOff { key, .. } => Some((*at, *key)),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn a_launch_waits_for_the_next_bar_and_then_loops() {
    let mut r = Rig::new();
    r.grid(vec![Some(slot(A, 4.0, &[(0.0, 1.0, 60)], None))]);
    r.e.handle.send(EngineMsg::Play);
    r.render(30_000);
    r.launch(Some(A), 4);
    r.render(10);
    assert_eq!(r.status.queued(), Some(A), "queued until the bar line");
    r.render(BAR as usize * 2);
    assert_eq!(r.ons(), vec![(BAR, 60), (2 * BAR, 60)]);
    assert_eq!(r.offs()[0], (BAR + BEAT, 60));
    assert_eq!(r.status.playing(), Some(A));
    assert_eq!(r.status.queued(), None);
}

#[test]
fn launching_while_stopped_cues_the_clip_for_play() {
    let mut r = Rig::new();
    r.grid(vec![Some(slot(
        A,
        2.0,
        &[(0.0, 0.5, 60), (1.0, 0.5, 62)],
        None,
    ))]);
    r.launch(Some(A), 4);
    r.render(BEAT as usize);
    assert_eq!(r.status.playing(), Some(A));
    assert!(r.ons().is_empty(), "nothing plays while stopped");
    r.e.handle.send(EngineMsg::Play);
    r.render(2 * BEAT as usize + 10);
    let start = BEAT; // playback started after one beat of rendering
    assert_eq!(
        r.ons(),
        vec![(start, 60), (start + BEAT, 62), (start + 2 * BEAT, 60)]
    );

    // Stop keeps the cue; the next play starts the clip from its beginning.
    r.e.handle.send(EngineMsg::Stop);
    r.render(BEAT as usize / 2);
    assert_eq!(r.e.audio.active_clip_notes(), 0, "stop releases");
    assert_eq!(r.status.playing(), Some(A));
    r.log.lock().unwrap().clear();
    r.e.handle.send(EngineMsg::Play);
    r.render(100);
    let restart = start + 2 * BEAT + 10 + BEAT / 2;
    assert_eq!(r.ons(), vec![(restart, 60)]);
}

#[test]
fn the_timeline_loop_does_not_restart_grid_clips() {
    let mut r = Rig::new();
    r.grid(vec![Some(slot(
        A,
        4.0,
        &[
            (0.0, 0.5, 60),
            (1.0, 0.5, 61),
            (2.0, 0.5, 62),
            (3.0, 0.5, 63),
        ],
        None,
    ))]);
    r.e.handle.send(EngineMsg::SetLoop {
        enabled: true,
        start: MusicalTime::ZERO,
        end: MusicalTime::beats(1),
    });
    r.launch(Some(A), 0);
    r.e.handle.send(EngineMsg::Play);
    r.render(BAR as usize);
    assert_eq!(
        r.ons(),
        vec![(0, 60), (BEAT, 61), (2 * BEAT, 62), (3 * BEAT, 63)]
    );
}

#[test]
fn follow_actions_move_between_clips() {
    let mut r = Rig::new();
    let next = Some(Follow {
        target: FollowTarget::Next,
        after_loops: 2,
        chance: 1.0,
    });
    r.grid(vec![
        Some(slot(A, 1.0, &[(0.0, 0.5, 60)], next)),
        None,
        Some(slot(B, 1.0, &[(0.0, 0.5, 64)], next)),
    ]);
    r.launch(Some(A), 0);
    r.e.handle.send(EngineMsg::Play);
    r.render(5 * BEAT as usize + 10);
    let keys: Vec<u8> = r.ons().iter().map(|o| o.1).collect();
    assert_eq!(
        keys,
        vec![60, 60, 64, 64, 60, 60],
        "two loops each, skipping the gap"
    );
    assert_eq!(r.ons()[2].0, 2 * BEAT);
}

#[test]
fn stop_follow_action_and_queued_stop_end_the_track() {
    let mut r = Rig::new();
    let stop = Some(Follow {
        target: FollowTarget::Stop,
        after_loops: 1,
        chance: 1.0,
    });
    r.grid(vec![Some(slot(A, 2.0, &[(0.0, 4.0, 60)], stop))]);
    r.launch(Some(A), 0);
    r.e.handle.send(EngineMsg::Play);
    r.render(3 * BEAT as usize);
    assert_eq!(r.ons(), vec![(0, 60)]);
    assert_eq!(r.offs(), vec![(2 * BEAT, 60)], "cut at the clip end");
    assert_eq!(r.status.playing(), None);

    // A queued stop ends a long note at the bar line.
    r.log.lock().unwrap().clear();
    r.grid(vec![Some(slot(A, 8.0, &[(0.0, 8.0, 60)], None))]);
    r.launch(Some(A), 4); // at bar 2 (sample 4 beats)
    r.render(BEAT as usize + 100);
    r.launch(None, 4); // at bar 3
    r.render(BAR as usize);
    assert_eq!(r.ons(), vec![(BAR, 60)]);
    assert_eq!(r.offs(), vec![(2 * BAR, 60)]);
    assert_eq!(r.status.playing(), None);
}

#[test]
fn switching_clips_cuts_the_old_one_at_the_launch_point() {
    let mut r = Rig::new();
    r.grid(vec![
        Some(slot(A, 4.0, &[(0.0, 4.0, 60)], None)),
        Some(slot(B, 4.0, &[(0.0, 1.0, 64)], None)),
    ]);
    r.launch(Some(A), 0);
    r.e.handle.send(EngineMsg::Play);
    r.render(BEAT as usize);
    r.launch(Some(B), 2);
    r.render(2 * BEAT as usize);
    assert_eq!(r.ons(), vec![(0, 60), (2 * BEAT, 64)]);
    assert_eq!(r.offs(), vec![(2 * BEAT, 60)]);
}

#[test]
fn deleting_the_playing_clip_stops_it() {
    let mut r = Rig::new();
    r.grid(vec![Some(slot(A, 4.0, &[(0.0, 4.0, 60)], None))]);
    r.launch(Some(A), 0);
    r.e.handle.send(EngineMsg::Play);
    r.render(BEAT as usize);
    assert_eq!(r.e.audio.active_clip_notes(), 1);
    r.grid(vec![None]);
    r.render(1000);
    assert_eq!(r.e.audio.active_clip_notes(), 0);
    assert_eq!(r.offs().len(), 1);
    assert_eq!(r.status.playing(), None);
}

#[test]
fn a_track_playing_a_grid_clip_ignores_its_timeline() {
    let mut r = Rig::new();
    r.e.handle.send(EngineMsg::Sequences(Box::new(Sequences {
        tracks: vec![TrackSequence {
            target: SYNTH,
            notes: (0..8)
                .map(|i| SeqNote {
                    start: MusicalTime::beats(i),
                    end: MusicalTime::beats(i) + beats(0.5),
                    key: 40,
                    velocity: 1.0,
                    id: i as u32 + 1,
                })
                .collect(),
        }],
    })));
    r.grid(vec![Some(slot(A, 1.0, &[(0.0, 0.5, 60)], None))]);
    r.e.handle.send(EngineMsg::Play);
    r.render(BEAT as usize + 10);
    r.launch(Some(A), 4);
    r.render(BAR as usize);
    let ons = r.ons();
    assert!(
        ons.contains(&(BEAT, 40)),
        "timeline plays before the launch"
    );
    assert!(
        ons.iter().filter(|o| o.0 >= BAR).all(|o| o.1 == 60),
        "only the clip after it: {ons:?}"
    );
    assert_eq!(
        r.e.handle.status().dropped_events.load(Ordering::Relaxed),
        0
    );
}

#[test]
fn the_timeline_is_silenced_from_the_launch_sample_on() {
    let mut r = Rig::new();
    let note = |start: f64, key: u8, id: u32| SeqNote {
        start: beats(start),
        end: beats(start + 0.002),
        key,
        velocity: 1.0,
        id,
    };
    r.e.handle.send(EngineMsg::Sequences(Box::new(Sequences {
        tracks: vec![TrackSequence {
            target: SYNTH,
            notes: vec![
                SeqNote {
                    end: beats(6.0),
                    ..note(2.0, 44, 4)
                },
                note(3.995, 41, 1),
                note(4.005, 43, 2),
                note(8.005, 42, 3),
            ],
        }],
    })));
    r.grid(vec![Some(slot(A, 1.0, &[(0.0, 0.5, 60)], None))]);
    r.e.handle.send(EngineMsg::Play);
    // Whole blocks of 448 put bar 2 (sample 96 000) in the block from
    // 95 872 to 96 320 and bar 3 (192 000) in the one from 191 744 to
    // 192 192, each after a timeline note and before one.
    let block = 448;
    r.render_in(53 * block, block);
    r.launch(Some(A), 4);
    r.render_in(214 * block, block);
    r.launch(None, 4);
    r.render_in(215 * block, block);
    let keys: Vec<u8> = r.ons().iter().map(|o| o.1).collect();
    assert!(keys.contains(&41), "before the launch: {keys:?}");
    assert!(!keys.contains(&43), "after the launch: {keys:?}");
    assert!(keys.contains(&42), "after the stop: {keys:?}");
    assert!(
        r.offs().contains(&(BAR, 44)),
        "a sounding timeline note ends at the launch: {:?}",
        r.offs()
    );
}

#[test]
fn a_clip_that_starts_and_stops_in_one_block_still_silences_the_timeline() {
    let mut r = Rig::new();
    let note = |start: f64, end: f64, key: u8, id: u32| SeqNote {
        start: beats(start),
        end: beats(end),
        key,
        velocity: 1.0,
        id,
    };
    r.e.handle.send(EngineMsg::Sequences(Box::new(Sequences {
        tracks: vec![TrackSequence {
            target: SYNTH,
            notes: vec![
                note(2.0, 6.0, 44, 1),
                note(4.004, 4.005, 43, 2),
                note(4.012, 4.013, 42, 3),
            ],
        }],
    })));
    // 240 samples long, then the track stops: bar 2 starts at 96 000, the
    // stop comes at 96 240, both in the block from 95 872 to 96 320.
    let stop = Some(Follow {
        target: FollowTarget::Stop,
        after_loops: 1,
        chance: 1.0,
    });
    r.grid(vec![Some(slot(A, 0.01, &[(0.0, 0.005, 60)], stop))]);
    r.e.handle.send(EngineMsg::Play);
    let block = 448;
    r.render_in(53 * block, block);
    r.launch(Some(A), 4);
    r.render_in(215 * block, block);
    let keys: Vec<u8> = r.ons().iter().map(|o| o.1).collect();
    assert!(keys.contains(&60), "the clip plays: {keys:?}");
    assert!(!keys.contains(&43), "silent while it plays: {keys:?}");
    assert!(keys.contains(&42), "back after it stops: {keys:?}");
    assert!(
        r.offs().contains(&(BAR, 44)),
        "the sounding note ends at the launch: {:?}",
        r.offs()
    );
    assert!(
        r.offs().contains(&(96_312, 42)),
        "the note after the stop keeps its length: {:?}",
        r.offs()
    );
}
