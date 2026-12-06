//! Engine integration tests. The allocation-checking allocator is installed,
//! so any allocation inside the audio callback aborts the test (spec §9.2).

use musicer_devices::sine::SineSynth;
use musicer_engine::internal::{Metronome, TrackMixer};
use musicer_engine::*;
use musicer_engine_api::*;
use musicer_time::{MusicalTime, TempoMap, TimeSignature, TimeSignatureMap};
use std::sync::Arc;
use std::time::Instant;

// The checker only exists in debug builds (assert_no_alloc's `disable_release`).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: f64 = 48_000.0;
const SYNTH: NodeKey = NodeKey::Device(1);
const MIXER: NodeKey = NodeKey::TrackMixer(1);

fn cfg() -> ProcessConfig {
    ProcessConfig {
        sample_rate: SR,
        max_block: MAX_BLOCK,
    }
}

fn activated<P: Processor + 'static>(mut p: P) -> Box<dyn Processor> {
    p.activate(&cfg());
    Box::new(p)
}

/// Synth → track mixer → master, plus a metronome. `carry` reuses the
/// synth and mixer processors of the current plan.
fn plan(generation: u64, carry: bool, synth: Option<Box<dyn Processor>>) -> Box<RenderPlan> {
    let synth_node = if carry {
        Node::carried(SYNTH, vec![])
    } else {
        Node::new(
            SYNTH,
            synth.unwrap_or_else(|| activated(SineSynth::new())),
            vec![],
        )
    };
    let meter = Arc::new(MeterSlot::default());
    let mixer_node = if carry {
        Node::carried(MIXER, vec![0])
    } else {
        Node::new(
            MIXER,
            activated(TrackMixer::new(meter.clone(), 0.0, 0.0, false)),
            vec![0],
        )
    };
    let nodes = vec![
        synth_node,
        mixer_node,
        Node::new(
            NodeKey::Master,
            activated(TrackMixer::new(meter, 0.0, 0.0, false)),
            vec![1],
        ),
        Node::new(NodeKey::Metronome, activated(Metronome::new()), vec![]),
    ];
    Box::new(RenderPlan::new(nodes, generation).unwrap())
}

fn time_maps(bpm: f64) -> Box<TimeMaps> {
    Box::new(TimeMaps {
        tempo: TempoMap::constant(bpm).unwrap(),
        signature: TimeSignatureMap::constant(TimeSignature::FOUR_FOUR),
    })
}

fn note(start_beats: f64, len_beats: f64, key: u8, id: u32) -> SeqNote {
    SeqNote {
        start: MusicalTime::from_beats_f64(start_beats),
        end: MusicalTime::from_beats_f64(start_beats + len_beats),
        key,
        velocity: 1.0,
        id,
    }
}

fn sequences(notes: Vec<SeqNote>) -> Box<Sequences> {
    Box::new(Sequences {
        tracks: vec![TrackSequence {
            target: SYNTH,
            notes,
        }],
    })
}

/// Renders `frames` frames in callbacks of `block` frames; returns the left channel.
fn render(audio: &mut EngineAudio, frames: usize, block: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    let mut l = vec![0.0f32; block];
    let mut r = vec![0.0f32; block];
    let mut done = 0;
    while done < frames {
        let n = block.min(frames - done);
        {
            let mut outs: [&mut [f32]; 2] = [&mut l[..n], &mut r[..n]];
            audio.process(&mut outs);
        }
        out.extend_from_slice(&l[..n]);
        done += n;
    }
    out
}

fn onsets(samples: &[f32]) -> Vec<usize> {
    // A note onset: signal after at least 2 ms of silence.
    let mut result = Vec::new();
    let mut silent_run = usize::MAX / 2;
    for (i, s) in samples.iter().enumerate() {
        if s.abs() > 1e-6 {
            if silent_run >= 96 {
                result.push(i);
            }
            silent_run = 0;
        } else {
            silent_run += 1;
        }
    }
    result
}

fn max_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

fn new_engine() -> Engine {
    let mut e = create(EngineConfig::new(SR));
    e.handle.send(EngineMsg::TimeMaps(time_maps(120.0)));
    e.handle.send(EngineMsg::Plan(plan(1, false, None)));
    e
}

#[test]
fn notes_start_on_the_exact_sample() {
    let mut e = new_engine();
    e.handle.send(EngineMsg::Sequences(sequences(vec![note(
        1.0, 0.25, 69, 1,
    )])));
    e.handle.send(EngineMsg::Play);
    // Odd callback size, so the onset falls inside a callback.
    let out = render(&mut e.audio, 48_000, 333);
    let first = out.iter().position(|s| s.abs() > 0.0).unwrap();
    // Beat 1 at 120 BPM = 24,000 samples; a sine starts at zero phase, so
    // the first non-zero sample is at most one later.
    assert!(
        (24_000..=24_001).contains(&first),
        "first sample at {first}"
    );
}

#[test]
fn loop_repeats_and_releases_at_the_wrap() {
    let mut e = new_engine();
    // A note longer than the 1-beat loop: it must be cut at each wrap.
    e.handle
        .send(EngineMsg::Sequences(sequences(vec![note(0.0, 4.0, 60, 1)])));
    e.handle.send(EngineMsg::SetLoop {
        enabled: true,
        start: MusicalTime::ZERO,
        end: MusicalTime::beats(1),
    });
    e.handle.send(EngineMsg::Play);
    render(&mut e.audio, 24_000 * 4 + 100, 256);
    assert_eq!(e.audio.active_notes(), 1, "exactly one instance sounding");
    let pos = e
        .handle
        .status()
        .sample_position
        .load(std::sync::atomic::Ordering::Relaxed);
    assert!(pos < 24_000, "playhead wrapped: {pos}");
}

#[test]
fn stop_releases_everything_and_second_stop_rewinds() {
    let mut e = new_engine();
    e.handle.send(EngineMsg::Sequences(sequences(vec![
        note(0.0, 8.0, 60, 1),
        note(0.0, 8.0, 64, 2),
    ])));
    e.handle.send(EngineMsg::Play);
    render(&mut e.audio, 4800, 256);
    assert_eq!(e.audio.active_notes(), 2);
    e.handle.send(EngineMsg::Stop);
    let tail = render(&mut e.audio, 48_000, 256);
    assert_eq!(e.audio.active_notes(), 0);
    assert!(tail[40_000..].iter().all(|s| *s == 0.0), "release finished");
    let st = e.handle.status().clone();
    assert!(
        st.sample_position
            .load(std::sync::atomic::Ordering::Relaxed)
            > 0
    );
    e.handle.send(EngineMsg::Stop);
    render(&mut e.audio, 256, 256);
    assert_eq!(
        st.sample_position
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
}

#[test]
fn edits_during_playback_are_glitch_free() {
    let mut e = new_engine();
    e.handle.send(EngineMsg::Sequences(sequences(vec![note(
        0.0, 16.0, 57, 1,
    )])));
    e.handle.send(EngineMsg::Play);
    let mut all = render(&mut e.audio, 9600, 128);

    // Parameter change (gain), plan swap with carried processors, sequence
    // swap and tempo change, all while the note sounds.
    e.handle.send(EngineMsg::Param {
        node: SYNTH,
        index: 5,
        value: 0.5,
    });
    all.extend(render(&mut e.audio, 4800, 128));
    e.handle.send(EngineMsg::Plan(plan(2, true, None)));
    all.extend(render(&mut e.audio, 4800, 128));
    e.handle.send(EngineMsg::Sequences(sequences(vec![
        note(0.0, 16.0, 57, 1),
        note(8.0, 1.0, 60, 2),
    ])));
    e.handle.send(EngineMsg::TimeMaps(time_maps(90.0)));
    e.handle.send(EngineMsg::Param {
        node: MIXER,
        index: TrackMixer::VOLUME_DB,
        value: -12.0,
    });
    all.extend(render(&mut e.audio, 9600, 128));

    // A 220 Hz sine at this level moves at most ~0.02 per sample. A dropped
    // voice, reset phase or unsmoothed gain jump would far exceed that.
    let step = max_step(&all[1000..]);
    assert!(step < 0.05, "discontinuity of {step}");
    assert!(
        all[all.len() - 100..].iter().any(|s| s.abs() > 1e-3),
        "note still sounding after swaps"
    );
    assert_eq!(
        e.handle
            .status()
            .dropped_events
            .load(std::sync::atomic::Ordering::Relaxed),
        0
    );
}

#[test]
fn tempo_change_keeps_musical_position() {
    let mut e = new_engine();
    e.handle.send(EngineMsg::Play);
    render(&mut e.audio, 48_000, 512); // 2 beats at 120 BPM
    e.handle.send(EngineMsg::TimeMaps(time_maps(60.0)));
    render(&mut e.audio, 1, 1);
    let ticks = e
        .handle
        .status()
        .position_ticks
        .load(std::sync::atomic::Ordering::Relaxed);
    let beats = MusicalTime(ticks).as_beats_f64();
    assert!((beats - 2.0).abs() < 0.001, "at {beats} beats");
}

#[test]
fn live_notes_reach_armed_instruments() {
    let mut e = new_engine();
    let mut armed = [None; MAX_ARMED];
    armed[0] = Some(SYNTH);
    e.handle.send(EngineMsg::SetArmed(armed));
    render(&mut e.audio, 256, 256);
    assert!(e.live.send(LiveEvent::NoteOn {
        key: 64,
        velocity: 0.8,
        at: Instant::now()
    }));
    let held = render(&mut e.audio, 9600, 256);
    assert!(
        held.iter().any(|s| s.abs() > 0.01),
        "live note sounds while stopped"
    );
    e.live.send(LiveEvent::AllNotesOff);
    let after = render(&mut e.audio, 96_000, 256);
    assert!(
        after[90_000..].iter().all(|s| *s == 0.0),
        "all notes off releases"
    );

    // Sustain holds a released live note until the pedal lifts.
    e.live.send(LiveEvent::Sustain {
        on: true,
        at: Instant::now(),
    });
    e.live.send(LiveEvent::NoteOn {
        key: 60,
        velocity: 0.8,
        at: Instant::now(),
    });
    render(&mut e.audio, 512, 256);
    e.live.send(LiveEvent::NoteOff {
        key: 60,
        at: Instant::now(),
    });
    let pedal = render(&mut e.audio, 96_000, 256);
    assert!(
        pedal[90_000..].iter().any(|s| s.abs() > 1e-3),
        "held by the pedal"
    );
    e.live.send(LiveEvent::Sustain {
        on: false,
        at: Instant::now(),
    });
    let released = render(&mut e.audio, 96_000, 256);
    assert!(released[90_000..].iter().all(|s| *s == 0.0));
}

#[test]
fn metronome_clicks_on_every_beat() {
    let mut e = new_engine();
    e.handle.send(EngineMsg::SetMetronome(true));
    e.handle.send(EngineMsg::Play);
    let out = render(&mut e.audio, 24_000 * 4, 480);
    // Clicks start at zero phase, so the first non-zero sample is one later.
    assert_eq!(onsets(&out), vec![1, 24_001, 48_001, 72_001]);
}

struct Panicker;
impl Processor for Panicker {
    fn activate(&mut self, _: &ProcessConfig) {}
    fn set_param(&mut self, _: u32, _: f32) {}
    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        if !ctx.events.is_empty() {
            panic!("deliberate test panic");
        }
        ProcessStatus::Continue
    }
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "panicking allocates; debug builds abort by design"
)]
fn a_panicking_processor_is_disabled_and_the_rest_keeps_running() {
    let mut e = create(EngineConfig::new(SR));
    e.handle
        .send(EngineMsg::Plan(plan(1, false, Some(Box::new(Panicker)))));
    e.handle.send(EngineMsg::SetMetronome(true));
    e.handle
        .send(EngineMsg::Sequences(sequences(vec![note(0.0, 1.0, 60, 1)])));
    e.handle.send(EngineMsg::Play);
    let out = render(&mut e.audio, 24_000, 256);
    assert_eq!(
        e.handle
            .status()
            .failed_nodes
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
    assert!(out.iter().any(|s| s.abs() > 0.0), "metronome still audible");
}
