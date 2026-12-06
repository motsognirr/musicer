use super::*;
use musicer_engine_api::{AudioBuffer, Event, ParamMapping};
use musicer_time::MusicalTime;

const SR: f64 = 48_000.0;
const BLOCK: usize = 256;

struct Harness {
    synth: AnalogSynth,
    input: AudioBuffer,
    output: AudioBuffer,
    left: Vec<f32>,
    right: Vec<f32>,
    transport: TransportInfo,
}

impl Harness {
    fn new() -> Self {
        Self::with(&[])
    }

    /// A synth with some parameters changed from their defaults (plain values).
    fn with(params: &[(&str, f32)]) -> Self {
        let mut synth = AnalogSynth::new();
        synth.activate(&ProcessConfig {
            sample_rate: SR,
            max_block: BLOCK,
        });
        for (key, plain) in params {
            set_plain(&mut synth, key, *plain);
        }
        Self {
            synth,
            input: AudioBuffer::new(2, BLOCK),
            output: AudioBuffer::new(2, BLOCK),
            left: Vec::new(),
            right: Vec::new(),
            transport: TransportInfo {
                bpm: 120.0,
                sample_rate: SR,
                ..TransportInfo::default()
            },
        }
    }

    fn block(&mut self, events: &[Event]) -> ProcessStatus {
        let Self {
            synth,
            input,
            output,
            transport,
            ..
        } = self;
        let status = assert_no_alloc::assert_no_alloc(|| {
            synth.process(&mut ProcessContext {
                input,
                output,
                events,
                transport,
                frames: BLOCK,
            })
        });
        self.left
            .extend_from_slice(&self.output.channel(0)[..BLOCK]);
        self.right
            .extend_from_slice(&self.output.channel(1)[..BLOCK]);
        status
    }

    fn run(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.block(&[]);
        }
    }
}

fn set_plain(synth: &mut AnalogSynth, key: &str, plain: f32) {
    let i = DESCRIPTOR
        .param_index(key)
        .unwrap_or_else(|| panic!("no parameter {key}"));
    synth.set_param(i as u32, PARAMS[i].mapping.to_normalized(plain));
}

fn param_event(key: &str, plain: f32) -> Event {
    let i = DESCRIPTOR.param_index(key).unwrap();
    Event {
        offset: 0,
        kind: EventKind::Param {
            index: i as u32,
            value: PARAMS[i].mapping.to_normalized(plain),
        },
    }
}

fn on(offset: u32, key: u8) -> Event {
    Event {
        offset,
        kind: EventKind::NoteOn {
            note_id: key as u32,
            key,
            velocity: 1.0,
        },
    }
}

fn off(offset: u32, key: u8) -> Event {
    Event {
        offset,
        kind: EventKind::NoteOff {
            note_id: key as u32,
            key,
        },
    }
}

/// A plain sine: one oscillator, no filter, sub, drift or velocity.
const PURE_SINE: &[(&str, f32)] = &[
    ("osc1.wave", 0.0),
    ("osc2.level", 0.0),
    ("sub.level", 0.0),
    ("filter1.type", 0.0),
    ("voice.drift", 0.0),
    ("out.clip", 0.0),
];

fn rising_crossings(signal: &[f32]) -> usize {
    signal
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count()
}

fn rms(signal: &[f32]) -> f32 {
    (signal.iter().map(|s| s * s).sum::<f32>() / signal.len().max(1) as f32).sqrt()
}

/// RMS of the first difference: a rough measure of high-frequency content.
fn brightness(signal: &[f32]) -> f32 {
    let d: Vec<f32> = signal.windows(2).map(|w| w[1] - w[0]).collect();
    rms(&d) / rms(signal).max(1e-9)
}

#[test]
fn plays_in_tune_from_its_offset() {
    let mut h = Harness::with(PURE_SINE);
    h.block(&[on(100, 69)]);
    assert!(h.left[..100].iter().all(|s| *s == 0.0), "silent before");
    assert!(h.left[101..BLOCK].iter().any(|s| *s != 0.0));
    h.run(220);
    let second = &h.left[4800..4800 + 48_000];
    assert!((439..=441).contains(&rising_crossings(second)));

    let mut h = Harness::with(PURE_SINE);
    set_plain(&mut h.synth, "osc1.octave", 1.0);
    set_plain(&mut h.synth, "osc1.semi", -12.0);
    set_plain(&mut h.synth, "osc1.fine", 0.0);
    h.block(&[on(0, 57)]);
    h.run(220);
    let n = rising_crossings(&h.left[4800..4800 + 48_000]);
    assert!((219..=221).contains(&n), "octave and semi cancel: {n}");
}

#[test]
fn releases_then_sleeps() {
    let mut h = Harness::new();
    assert_eq!(h.block(&[]), ProcessStatus::Sleep, "idle synth sleeps");
    assert_eq!(h.block(&[on(0, 60)]), ProcessStatus::Continue);
    h.run(20);
    h.block(&[off(0, 60)]);
    let mut status = ProcessStatus::Continue;
    for _ in 0..1000 {
        status = h.block(&[]);
        if status == ProcessStatus::Sleep {
            break;
        }
    }
    assert_eq!(status, ProcessStatus::Sleep);
    assert_eq!(h.synth.active_voices(), 0);
    assert_eq!(h.block(&[]), ProcessStatus::Sleep);
    assert!(h.output.is_silent(BLOCK));
}

#[test]
fn the_default_patch_sounds_and_is_well_behaved() {
    let mut h = Harness::new();
    h.block(&[on(0, 57), on(0, 60), on(0, 64)]);
    h.run(150);
    let tail = &h.left[BLOCK * 20..];
    let level = rms(tail);
    assert!(level > 0.05 && level < 0.7, "rms {level}");
    assert!(
        h.left
            .iter()
            .chain(&h.right)
            .all(|s| s.is_finite() && s.abs() <= 1.0)
    );
    // Two detuned saws through a low-pass: well below a raw saw's brightness.
    assert!(brightness(tail) < 0.25, "{}", brightness(tail));
}

#[test]
fn voice_count_limits_polyphony_and_steals_the_oldest() {
    let mut h = Harness::with(&[("voice.count", 4.0)]);
    let events: Vec<Event> = (0..10).map(|i| on(i, 40 + i as u8)).collect();
    h.block(&events);
    assert_eq!(h.synth.active_voices(), 4);
    let mut keys: Vec<u8> = h
        .synth
        .voices
        .iter()
        .filter(|v| v.active)
        .map(|v| v.key)
        .collect();
    keys.sort();
    assert_eq!(keys, [46, 47, 48, 49]);

    // Lowering the count releases the voices above it.
    h.block(&[param_event("voice.count", 2.0)]);
    h.run(220);
    assert_eq!(h.synth.active_voices(), 2);
}

#[test]
fn same_note_mode_reuses_the_voice() {
    let mut h = Harness::with(&[("voice.steal", 2.0)]);
    h.block(&[on(0, 60)]);
    h.block(&[off(0, 60), on(10, 60)]);
    assert_eq!(h.synth.active_voices(), 1);
    let mut h = Harness::new();
    h.block(&[on(0, 60)]);
    h.block(&[off(0, 60), on(10, 60)]);
    assert_eq!(h.synth.active_voices(), 2, "the old note rings out");
}

#[test]
fn sustain_pedal_holds_released_notes() {
    let mut h = Harness::new();
    let pedal = |down| Event {
        offset: 0,
        kind: EventKind::sustain(down),
    };
    h.block(&[pedal(true), on(0, 60)]);
    h.block(&[off(0, 60)]);
    h.run(400);
    assert_eq!(h.synth.active_voices(), 1, "held by the pedal");
    h.block(&[pedal(false)]);
    h.run(400);
    assert_eq!(h.synth.active_voices(), 0);
}

#[test]
fn legato_glides_without_retriggering() {
    let mut h = Harness::with(&[
        ("voice.mode", 2.0),
        ("glide.mode", 2.0),
        ("glide.time", 0.1),
    ]);
    h.block(&[on(0, 60)]);
    h.run(10);
    let env_before = h.synth.voices[0].level();
    h.block(&[on(0, 72)]);
    assert_eq!(h.synth.active_voices(), 1);
    let v = &h.synth.voices[0];
    assert!(v.pitch > 60.0 && v.pitch < 64.0, "gliding: {}", v.pitch);
    assert!(v.level() <= env_before + 1e-3, "no new attack");
    h.run(20);
    assert_eq!(h.synth.voices[0].pitch, 72.0, "arrived after 0.1 s");
    // Releasing the top note returns to the held one.
    h.block(&[off(0, 72)]);
    h.run(20);
    assert_eq!(h.synth.voices[0].pitch, 60.0);
    assert!(h.synth.voices[0].gate);
    h.block(&[off(0, 60)]);
    h.run(400);
    assert_eq!(h.synth.active_voices(), 0);
}

#[test]
fn mono_retriggers_and_uses_one_voice() {
    let mut h = Harness::with(&[("voice.mode", 1.0)]);
    h.block(&[on(0, 60), on(0, 64), on(0, 67)]);
    assert_eq!(h.synth.active_voices(), 1);
    assert_eq!(h.synth.voices[0].key, 67);
    h.block(&[off(0, 67)]);
    assert_eq!(h.synth.voices[0].key, 64, "last-note priority");
}

#[test]
fn cutoff_and_envelope_shape_the_tone() {
    let render = |params: &[(&str, f32)]| {
        let mut all = vec![
            ("osc2.level", 0.0),
            ("sub.level", 0.0),
            ("voice.drift", 0.0),
            ("filter1.env", 0.0),
            ("filter1.keytrack", 0.0),
            ("mod2.amount", 0.0),
        ];
        all.extend_from_slice(params);
        let mut h = Harness::with(&all);
        h.block(&[on(0, 48)]);
        h.run(100);
        brightness(&h.left[BLOCK * 20..])
    };
    let dark = render(&[("filter1.cutoff", 300.0)]);
    let bright = render(&[("filter1.cutoff", 12_000.0)]);
    assert!(bright > dark * 3.0, "{dark} vs {bright}");
    let hp = render(&[("filter1.type", 4.0), ("filter1.cutoff", 3_000.0)]);
    assert!(
        hp > bright,
        "high-pass keeps only the top: {hp} vs {bright}"
    );
    let opened = render(&[
        ("filter1.cutoff", 300.0),
        ("filter1.env", 0.6),
        ("env2.sustain", 1.0),
    ]);
    assert!(opened > dark * 2.0, "envelope opens the filter");
}

#[test]
fn parameter_changes_glide_without_clicks() {
    let mut h = Harness::with(PURE_SINE);
    set_plain(&mut h.synth, "osc1.level", 1.0);
    h.block(&[on(0, 45)]);
    h.run(40);
    let start = h.left.len();
    h.block(&[param_event("out.level", -48.0)]);
    h.block(&[param_event("out.level", 6.0)]);
    h.run(10);
    // A 110 Hz sine at this level moves by < 0.01 per sample; a jump in
    // gain would show as a much larger step.
    let max_step = h.left[start - 1..]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(max_step < 0.03, "{max_step}");
}

#[test]
fn unison_spreads_voices_in_stereo() {
    let mut h = Harness::with(&[
        ("osc1.unison", 7.0),
        ("osc1.spread", 1.0),
        ("osc1.detune", 0.5),
        ("osc2.level", 0.0),
        ("sub.level", 0.0),
    ]);
    h.block(&[on(0, 60)]);
    h.run(100);
    let (l, r) = (&h.left[BLOCK * 20..], &h.right[BLOCK * 20..]);
    let diff: Vec<f32> = l.iter().zip(r).map(|(a, b)| a - b).collect();
    assert!(rms(&diff) > 0.2 * rms(l), "wide stereo");
    let mut mono = Harness::with(&[("osc2.level", 0.0), ("sub.level", 0.0)]);
    mono.block(&[on(0, 60)]);
    mono.run(20);
    assert_eq!(mono.left, mono.right, "a centered patch is mono");
}

#[test]
fn tempo_synced_lfo_follows_the_song_position() {
    let mut h = Harness::with(&[("lfo1.sync", 6.0)]); // 1/4
    h.transport.playing = true;
    h.transport.position = MusicalTime::from_beats_f64(3.25);
    h.block(&[]);
    // A quarter-note cycle, a quarter of the way in, then one block on.
    let expected = 0.25 + BLOCK as f64 / (SR * 0.5);
    assert!(
        (h.synth.free_phase[0] - expected).abs() < 1e-3,
        "{}",
        h.synth.free_phase[0]
    );
}

#[test]
fn pitch_bend_and_mod_matrix() {
    let mut h = Harness::with(PURE_SINE);
    set_plain(&mut h.synth, "voice.bend", 12.0);
    let bend_up = Event {
        offset: 0,
        kind: EventKind::Midi1 {
            data: [0xE0, 0x7F, 0x7F],
        },
    };
    h.block(&[bend_up, on(0, 57)]);
    h.run(220);
    let n = rising_crossings(&h.left[4800..4800 + 48_000]);
    assert!((438..=442).contains(&n), "an octave up: {n}");

    // Velocity → pitch through the matrix: +1 × 24 semitones at full velocity.
    let mut h = Harness::with(PURE_SINE);
    set_plain(&mut h.synth, "mod3.source", 5.0);
    set_plain(&mut h.synth, "mod3.dest", 1.0);
    set_plain(&mut h.synth, "mod3.amount", 1.0);
    h.block(&[on(0, 45)]);
    h.run(220);
    let n = rising_crossings(&h.left[4800..4800 + 48_000]);
    assert!((439..=441).contains(&n), "{n}");
}

/// Every option of every list parameter, plus random settings of all
/// parameters, stays finite and (with the soft clipper) within ±1.
#[test]
fn survives_every_option_and_random_patches() {
    let check = |h: &Harness, what: &str| {
        assert!(
            h.left
                .iter()
                .chain(&h.right)
                .all(|s| s.is_finite() && s.abs() <= 1.0),
            "{what}"
        );
    };
    for (i, p) in PARAMS.iter().enumerate() {
        let ParamMapping::Choice(options) = p.mapping else {
            continue;
        };
        for (o, option) in options.iter().enumerate() {
            let mut h = Harness::with(&[("osc3.level", 0.5), ("filter2.type", 3.0)]);
            h.synth
                .set_param(i as u32, p.mapping.to_normalized(o as f32));
            h.block(&[on(0, 36), on(0, 60), on(3, 96)]);
            h.run(6);
            h.block(&[off(0, 60)]);
            h.run(4);
            check(&h, &format!("{} = {option}", p.key));
        }
    }
    let mut rng = Rng::new(7);
    for round in 0..60 {
        let mut h = Harness::new();
        for i in 0..PARAMS.len() {
            h.synth.set_param(i as u32, rng.unit());
        }
        set_plain(&mut h.synth, "out.clip", 1.0);
        h.block(&[on(0, 30), on(0, 64), on(5, 100)]);
        h.run(8);
        h.block(&[
            param_event("filter1.reso", 1.0),
            param_event("filter2.reso", 1.0),
        ]);
        h.run(8);
        check(&h, &format!("random patch {round}"));
    }
}

#[test]
fn hard_sync_follows_the_master_pitch() {
    // Osc 2 alone, synced to (silent) osc 1: the fundamental is osc 1's.
    let mut h = Harness::with(&[
        ("osc1.level", 0.0),
        ("osc1.wave", 0.0),
        ("osc2.level", 1.0),
        ("osc2.wave", 0.0),
        ("osc2.fine", 0.0),
        ("osc2.semi", 7.0),
        ("osc2.sync", 1.0),
        ("sub.level", 0.0),
        ("filter1.type", 0.0),
        ("voice.drift", 0.0),
    ]);
    h.block(&[on(0, 45)]);
    h.run(220);
    let signal = &h.left[4800..4800 + 48_000];
    let mag = musicer_dsp_spectrum(signal);
    // Strongest partials sit on multiples of 110 Hz.
    let peak = (1..mag.len())
        .max_by(|&a, &b| mag[a].total_cmp(&mag[b]))
        .unwrap();
    let hz = peak as f64 * SR / 32_768.0;
    let harmonic = hz / 110.0;
    assert!(
        (harmonic - harmonic.round()).abs() < 0.05,
        "peak at {hz} Hz"
    );
}

/// Magnitude spectrum of the first 32768 samples.
fn musicer_dsp_spectrum(signal: &[f32]) -> Vec<f64> {
    let n = 32_768;
    let mut re: Vec<f64> = signal[..n].iter().map(|&s| s as f64).collect();
    let mut im = vec![0.0; n];
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * c - im[b] * s;
                let ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
    (0..n / 2).map(|k| re[k].hypot(im[k])).collect()
}

#[test]
fn descriptor_is_consistent() {
    let keys: std::collections::HashSet<_> = PARAMS.iter().map(|p| p.key).collect();
    assert_eq!(keys.len(), PARAMS.len(), "unique keys");
    for p in PARAMS {
        let n = p.normalized_default();
        assert!((0.0..=1.0).contains(&n), "{}", p.key);
        assert!(
            (p.mapping.to_plain(n) - p.default).abs() <= 1e-3 * p.default.abs().max(1.0),
            "{} default {} is representable",
            p.key,
            p.default
        );
    }
    let groups = DESCRIPTOR.grouped();
    assert!(
        groups.iter().all(|(g, _)| !g.name.is_empty()),
        "every parameter is in a named group"
    );
}

/// Sixteen voices of three unison-4 oscillators and two filters must render
/// well within real time (spec §8.6: one synth must not take the whole core).
#[test]
#[cfg_attr(debug_assertions, ignore = "timing needs an optimized build")]
fn full_polyphony_renders_faster_than_real_time() {
    let mut h = Harness::with(&[
        ("osc1.unison", 4.0),
        ("osc2.unison", 4.0),
        ("osc3.unison", 4.0),
        ("osc3.level", 0.5),
        ("filter2.type", 3.0),
        ("filter.routing", 1.0),
    ]);
    let events: Vec<Event> = (0..16).map(|i| on(i, 40 + 2 * i as u8)).collect();
    h.block(&events);
    // Thread CPU time, so tests running alongside don't skew it.
    let start = crate::fx::testing::thread_cpu_seconds();
    let blocks = (SR as usize) / BLOCK;
    h.run(blocks);
    let ratio = crate::fx::testing::thread_cpu_seconds() - start;
    assert_eq!(h.synth.active_voices(), 16);
    // About 0.2 s on a current desktop core; the margin absorbs slower
    // machines and busy CI runners.
    assert!(ratio < 0.4, "one second of audio took {ratio:.3} s");
}

#[test]
fn an_oscillator_raised_by_modulation_keeps_its_pan() {
    // Osc 2 is silent in the patch, panned hard left, and brought in by the
    // mod envelope: the output must be stereo.
    let mut h = Harness::with(&[
        ("osc1.level", 0.0),
        ("osc2.level", 0.0),
        ("osc2.pan", -1.0),
        ("sub.level", 0.0),
        ("env3.sustain", 1.0),
        ("mod3.source", 2.0),
        ("mod3.dest", 6.0),
        ("mod3.amount", 1.0),
    ]);
    h.block(&[on(0, 60)]);
    h.run(40);
    let (l, r) = (&h.left[BLOCK * 20..], &h.right[BLOCK * 20..]);
    assert!(rms(l) > 0.01, "audible");
    assert!(
        rms(r) < 0.05 * rms(l),
        "panned left: {} vs {}",
        rms(r),
        rms(l)
    );
}

#[test]
fn set_param_keeps_voices_within_the_count() {
    let mut h = Harness::new();
    let events: Vec<Event> = (0..6).map(|i| on(i, 50 + i as u8)).collect();
    h.block(&events);
    assert_eq!(h.synth.active_voices(), 6);
    set_plain(&mut h.synth, "voice.count", 2.0);
    h.run(200);
    assert_eq!(h.synth.active_voices(), 2);
}

#[test]
fn activate_starts_afresh_but_keeps_parameters() {
    let mut h = Harness::with(&[("voice.bend", 12.0)]);
    let bend_up = Event {
        offset: 0,
        kind: EventKind::Midi1 {
            data: [0xE0, 0x7F, 0x7F],
        },
    };
    let wheel = Event {
        offset: 0,
        kind: EventKind::Midi1 {
            data: [0xB0, 1, 127],
        },
    };
    h.block(&[bend_up, wheel, on(0, 60)]);
    h.synth.activate(&ProcessConfig {
        sample_rate: 44_100.0,
        max_block: BLOCK,
    });
    assert_eq!(h.synth.active_voices(), 0);
    assert_eq!((h.synth.bend, h.synth.modwheel), (0.0, 0.0));
    assert_eq!(h.synth.patch.bend_range, 12.0, "parameters survive");
}
