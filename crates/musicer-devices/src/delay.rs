//! "Delay" (spec §7.10): stereo or ping-pong echoes, tempo-synced or free
//! times, filters and saturation in the feedback path, tape-style wow,
//! freeze and ducking.
//!
//! When a delay time changes, the read position crossfades from the old
//! time to the new one, so turning the time knob never clicks.

use crate::fx::{self, Effect, NOTE_BEATS, NOTE_VALUES, Params, QUIET, ramp};
use musicer_dsp::{Svf, SvfCoefs, db_to_gain, soft_clip};
use musicer_engine_api::{
    DeviceDescriptor, DeviceRole, ParamDesc, ParamGroup, ParamMapping as M, ProcessConfig,
    ProcessContext, ProcessStatus, Processor, const_param_index,
};
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

pub const TYPE_ID: &str = "musicer.delay";

const OFF_ON: &[&str] = &["Off", "On"];
pub const MODES: &[&str] = &["Stereo", "Ping-pong"];

/// Longest delay time.
pub const MAX_SECONDS: f32 = 4.0;
/// Wow depth at full modulation.
const MOD_SECONDS: f32 = 0.002;
/// Length of the crossfade when the delay time changes.
const FADE_SECONDS: f32 = 0.05;

pub static PARAMS: &[ParamDesc] = &[
    ParamDesc {
        key: "time.sync",
        name: "Sync",
        default: 1.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "time.link",
        name: "Link L/R",
        default: 1.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "time.left",
        name: "Left",
        default: 10.0,
        mapping: M::Choice(NOTE_VALUES),
        unit: "",
    },
    ParamDesc {
        key: "time.right",
        name: "Right",
        default: 10.0,
        mapping: M::Choice(NOTE_VALUES),
        unit: "",
    },
    ParamDesc {
        key: "time.left_ms",
        name: "Left time",
        default: 0.375,
        mapping: M::Exponential {
            min: 0.001,
            max: 2.0,
        },
        unit: "s",
    },
    ParamDesc {
        key: "time.right_ms",
        name: "Right time",
        default: 0.375,
        mapping: M::Exponential {
            min: 0.001,
            max: 2.0,
        },
        unit: "s",
    },
    ParamDesc {
        key: "fb.mode",
        name: "Mode",
        default: 0.0,
        mapping: M::Choice(MODES),
        unit: "",
    },
    ParamDesc {
        key: "fb.amount",
        name: "Feedback",
        default: 0.4,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "fb.low",
        name: "Low cut",
        default: 60.0,
        mapping: M::Exponential {
            min: 20.0,
            max: 2000.0,
        },
        unit: "Hz",
    },
    ParamDesc {
        key: "fb.high",
        name: "High cut",
        default: 8000.0,
        mapping: M::Exponential {
            min: 500.0,
            max: 20_000.0,
        },
        unit: "Hz",
    },
    ParamDesc {
        key: "fb.drive",
        name: "Drive",
        default: 0.0,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "fb.freeze",
        name: "Freeze",
        default: 0.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "mod.rate",
        name: "Rate",
        default: 0.6,
        mapping: M::Exponential {
            min: 0.05,
            max: 8.0,
        },
        unit: "Hz",
    },
    ParamDesc {
        key: "mod.depth",
        name: "Wow",
        default: 0.0,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "out.duck",
        name: "Ducking",
        default: 0.0,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "out.width",
        name: "Width",
        default: 1.0,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "out.mix",
        name: "Mix",
        default: 0.3,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "out.gain",
        name: "Output",
        default: 0.0,
        mapping: M::Linear {
            min: -24.0,
            max: 24.0,
        },
        unit: "dB",
    },
];

const N: usize = PARAMS.len();
const SYNC: usize = const_param_index(PARAMS, "time.sync");
const LINK: usize = const_param_index(PARAMS, "time.link");
const LEFT: usize = const_param_index(PARAMS, "time.left");
const RIGHT: usize = const_param_index(PARAMS, "time.right");
const LEFT_MS: usize = const_param_index(PARAMS, "time.left_ms");
const RIGHT_MS: usize = const_param_index(PARAMS, "time.right_ms");
const MODE: usize = const_param_index(PARAMS, "fb.mode");
const FEEDBACK: usize = const_param_index(PARAMS, "fb.amount");
const LOW: usize = const_param_index(PARAMS, "fb.low");
const HIGH: usize = const_param_index(PARAMS, "fb.high");
const DRIVE: usize = const_param_index(PARAMS, "fb.drive");
const FREEZE: usize = const_param_index(PARAMS, "fb.freeze");
const RATE: usize = const_param_index(PARAMS, "mod.rate");
const DEPTH: usize = const_param_index(PARAMS, "mod.depth");
const DUCK: usize = const_param_index(PARAMS, "out.duck");
const WIDTH: usize = const_param_index(PARAMS, "out.width");
const MIX: usize = const_param_index(PARAMS, "out.mix");
const GAIN: usize = const_param_index(PARAMS, "out.gain");

pub static DESCRIPTOR: DeviceDescriptor = DeviceDescriptor {
    type_id: TYPE_ID,
    name: "Delay",
    version: 1,
    role: DeviceRole::Effect,
    params: PARAMS,
    groups: &[
        ParamGroup {
            name: "Time",
            prefixes: &["time."],
            columns: 0,
        },
        ParamGroup {
            name: "Feedback",
            prefixes: &["fb."],
            columns: 0,
        },
        ParamGroup {
            name: "Wow",
            prefixes: &["mod."],
            columns: 0,
        },
        ParamGroup {
            name: "Output",
            prefixes: &["out."],
            columns: 0,
        },
    ],
};

/// Dry and wet gains for a mix setting: the dry signal stays at full level
/// up to 50 %, the wet one reaches full level at 50 %.
pub(crate) fn mix_gains(mix: f32) -> (f32, f32) {
    ((2.0 * (1.0 - mix)).min(1.0), (2.0 * mix).min(1.0))
}

/// A delay line with a power-of-two length.
pub(crate) struct Line {
    buf: Vec<f32>,
    mask: usize,
    write: usize,
}

impl Line {
    pub(crate) fn new(min_len: usize) -> Self {
        let len = min_len.max(4).next_power_of_two();
        Self {
            buf: vec![0.0; len],
            mask: len - 1,
            write: 0,
        }
    }

    #[inline]
    pub(crate) fn push(&mut self, x: f32) {
        self.buf[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }

    /// The sample written `delay` samples ago (1 = the latest), with
    /// linear interpolation.
    #[inline]
    pub(crate) fn read_linear(&self, delay: f32) -> f32 {
        let d = delay.clamp(1.0, (self.mask - 1) as f32);
        let i = d as usize;
        let f = d - i as f32;
        let a = self.buf[self.write.wrapping_sub(i) & self.mask];
        let b = self.buf[self.write.wrapping_sub(i + 1) & self.mask];
        a + f * (b - a)
    }

    /// Like [`Line::read_linear`], with cubic (Hermite) interpolation.
    #[inline]
    pub(crate) fn read_cubic(&self, delay: f32) -> f32 {
        let d = delay.clamp(2.0, (self.mask - 2) as f32);
        let i = d as usize;
        let f = d - i as f32;
        let at = |k: usize| self.buf[self.write.wrapping_sub(k) & self.mask];
        let (y0, y1, y2, y3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * f + c2) * f + c1) * f + y1
    }

    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        self.buf.fill(0.0);
        self.write = 0;
    }
}

pub struct Delay {
    params: Params<N>,
    sample_rate: f32,
    bpm: f32,
    lines: [Line; 2],
    /// Delay time of the read head, in samples, per channel.
    delay: [f32; 2],
    /// While `fade < 1`, a second head at `fade_to` fades in.
    fade_to: [f32; 2],
    fade: [f32; 2],
    low: [Svf; 2],
    high: [Svf; 2],
    lfo: f32,
    duck_env: f32,
    /// Wet and dry gains, the duck amount and the output gain at the end of
    /// the last chunk.
    gains: [f32; 4],
    fade_step: f32,
    duck_release: f32,
    /// Samples since anything audible was written into the lines.
    quiet: usize,
}

impl Default for Delay {
    fn default() -> Self {
        Self::new()
    }
}

impl Delay {
    pub fn new() -> Self {
        Self {
            params: Params::new(PARAMS),
            sample_rate: 48_000.0,
            bpm: 120.0,
            lines: [Line::new(4), Line::new(4)],
            delay: [1.0; 2],
            fade_to: [1.0; 2],
            fade: [1.0; 2],
            low: [Svf::default(); 2],
            high: [Svf::default(); 2],
            lfo: 0.0,
            duck_env: 0.0,
            gains: [1.0, 0.0, 0.0, 1.0],
            fade_step: 1.0,
            duck_release: 0.0,
            quiet: usize::MAX / 2,
        }
    }

    /// The set delay times in samples.
    fn target_delay(&self) -> [f32; 2] {
        let p = &self.params;
        let seconds = |note: usize, ms: usize| {
            if p.on(SYNC) {
                let beats = NOTE_BEATS[p.choice(note).min(NOTE_BEATS.len() - 1)];
                beats * 60.0 / self.bpm.max(1.0)
            } else {
                p.get(ms)
            }
        };
        let left = seconds(LEFT, LEFT_MS);
        let right = if p.on(LINK) {
            left
        } else {
            seconds(RIGHT, RIGHT_MS)
        };
        [left, right].map(|s| (s.min(MAX_SECONDS) * self.sample_rate).max(1.0))
    }

    fn target_gains(&self) -> [f32; 4] {
        let (dry, wet) = mix_gains(self.params.get(MIX));
        [
            dry,
            wet,
            self.params.get(DUCK),
            db_to_gain(self.params.get(GAIN)),
        ]
    }
}

impl Effect for Delay {
    fn param(&mut self, index: u32, value: f32) {
        self.params.set(index, value);
    }

    fn chunk(&mut self, inp: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let n = inp[0].len();
        self.params.glide(n);
        let p = &self.params;
        let sr = self.sample_rate;
        let target = self.target_delay();
        let freeze = p.on(FREEZE);
        let ping_pong = p.choice(MODE) == 1;
        let feedback = if freeze { 1.0 } else { p.get(FEEDBACK) };
        let drive = 1.0 + 4.0 * p.get(DRIVE);
        let low = SvfCoefs::with_q(p.get(LOW), FRAC_1_SQRT_2, sr);
        let high = SvfCoefs::with_q(p.get(HIGH), FRAC_1_SQRT_2, sr);
        let depth = if freeze {
            0.0
        } else {
            p.get(DEPTH) * MOD_SECONDS * sr
        };
        let lfo_step = p.get(RATE) / sr;
        let width = p.get(WIDTH);
        let from = self.gains;
        let to = self.target_gains();
        let [out_l, out_r] = out;
        for i in 0..n {
            let x = [inp[0][i], inp[1][i]];
            self.lfo = (self.lfo + lfo_step).fract();
            let wow = [
                depth * (0.5 + 0.5 * (TAU * self.lfo).sin()),
                depth * (0.5 + 0.5 * (TAU * self.lfo).cos()),
            ];
            let mut y = [0.0f32; 2];
            let mut fb = [0.0f32; 2];
            for c in 0..2 {
                let line = &self.lines[c];
                y[c] = if self.fade[c] < 1.0 {
                    let f = self.fade[c] * std::f32::consts::FRAC_PI_2;
                    self.fade[c] += self.fade_step;
                    let old = line.read_cubic(self.delay[c] + wow[c]);
                    let new = line.read_cubic(self.fade_to[c] + wow[c]);
                    if self.fade[c] >= 1.0 {
                        self.delay[c] = self.fade_to[c];
                    }
                    old * f.cos() + new * f.sin()
                } else {
                    if (target[c] - self.delay[c]).abs() >= 0.5 {
                        self.fade_to[c] = target[c];
                        self.fade[c] = 0.0;
                    }
                    line.read_cubic(self.delay[c] + wow[c])
                };
                fb[c] = if freeze {
                    y[c]
                } else {
                    let h = self.low[c].process(&low, y[c]).high;
                    let v = self.high[c].process(&high, h).low;
                    if drive > 1.0 {
                        soft_clip(drive * v) / drive
                    } else {
                        v
                    }
                };
            }
            let input = if freeze { [0.0; 2] } else { x };
            let w = if ping_pong {
                [
                    0.5 * (input[0] + input[1]) + feedback * fb[1],
                    feedback * fb[0],
                ]
            } else {
                [input[0] + feedback * fb[0], input[1] + feedback * fb[1]]
            };
            self.lines[0].push(w[0]);
            self.lines[1].push(w[1]);
            if w[0].abs().max(w[1].abs()) < QUIET {
                self.quiet = self.quiet.saturating_add(1);
            } else {
                self.quiet = 0;
            }
            // Ducking: the echoes step back while the input plays.
            let level = x[0].abs().max(x[1].abs());
            self.duck_env = if level > self.duck_env {
                level
            } else {
                level + self.duck_release * (self.duck_env - level)
            };
            let duck = 1.0 / (1.0 + 10.0 * ramp(from[2], to[2], i, n) * self.duck_env);
            let m = 0.5 * (y[0] + y[1]);
            let s = 0.5 * (y[0] - y[1]) * width;
            let wet = ramp(from[1], to[1], i, n) * duck;
            let dry = ramp(from[0], to[0], i, n);
            let g = ramp(from[3], to[3], i, n);
            out_l[i] = (dry * x[0] + wet * (m + s)) * g;
            out_r[i] = (dry * x[1] + wet * (m - s)) * g;
        }
        self.gains = to;
    }

    fn tail_done(&self) -> bool {
        let longest = self.delay[0]
            .max(self.delay[1])
            .max(self.fade_to[0].max(self.fade_to[1]))
            + MOD_SECONDS * self.sample_rate
            + 4.0;
        !self.params.on(FREEZE) && self.quiet as f32 > longest
    }

    fn busy(&self) -> bool {
        self.params.is_gliding()
    }
}

impl Processor for Delay {
    fn activate(&mut self, config: &ProcessConfig) {
        self.sample_rate = config.sample_rate as f32;
        self.params.activate(self.sample_rate);
        let len = ((MAX_SECONDS + 2.0 * MOD_SECONDS) * self.sample_rate) as usize + 8;
        self.lines = [Line::new(len), Line::new(len)];
        self.delay = self.target_delay();
        self.fade = [1.0; 2];
        self.low = [Svf::default(); 2];
        self.high = [Svf::default(); 2];
        self.lfo = 0.0;
        self.duck_env = 0.0;
        self.gains = self.target_gains();
        self.fade_step = 1.0 / (FADE_SECONDS * self.sample_rate);
        self.duck_release = (-1.0 / (0.25 * self.sample_rate)).exp();
        self.quiet = usize::MAX / 2;
    }

    fn set_param(&mut self, index: u32, value: f32) {
        self.params.set_now(index, value);
        self.delay = self.target_delay();
        self.fade = [1.0; 2];
        self.gains = self.target_gains();
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        if ctx.transport.bpm > 0.0 {
            self.bpm = ctx.transport.bpm as f32;
        }
        fx::process(self, ctx)
    }
}

impl Delay {
    /// Empties the lines (for tests).
    #[cfg(test)]
    fn clear(&mut self) {
        for l in &mut self.lines {
            l.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::testing::*;

    fn delay(settings: &[(usize, f32)]) -> Delay {
        let mut d = Delay::new();
        // Wide-open filters and wet only, unless a test says otherwise.
        for (i, v) in [(LOW, 20.0), (HIGH, 20_000.0), (MIX, 0.5)] {
            d.set_param(i as u32, PARAMS[i].mapping.to_normalized(v));
        }
        for &(i, plain) in settings {
            d.set_param(i as u32, PARAMS[i].mapping.to_normalized(plain));
        }
        d.activate(&config());
        d.clear();
        d
    }

    fn impulse(len: usize) -> Vec<f32> {
        let mut x = vec![0.0; len];
        x[0] = 1.0;
        x
    }

    /// Index and value of the largest sample in `x[from..to]`.
    fn loudest(x: &[f32], from: usize, to: usize) -> (usize, f32) {
        (from..to).fold((from, 0.0), |(bi, bv), i| {
            if x[i].abs() > bv {
                (i, x[i].abs())
            } else {
                (bi, bv)
            }
        })
    }

    #[test]
    fn echoes_arrive_on_time() {
        let x = impulse(20_000);
        let s = [(SYNC, 0.0), (LEFT_MS, 0.1), (FEEDBACK, 0.5)];
        let (l, r, _) = run(&mut delay(&s), &x, &vec![0.0; x.len()], &[]);
        // 50 % mix: dry at full level, wet at full level.
        assert!((l[0] - 1.0).abs() < 1e-3);
        let (i1, _) = loudest(&l, 100, 7000);
        let (i2, _) = loudest(&l, 7000, 12_000);
        assert!((i1 as i32 - 4800).abs() <= 1 && (i2 as i32 - 9600).abs() <= 2);
        // Each pass through the loop keeps a quarter of the energy (half
        // the amplitude), less a little that the filters take.
        let energy = |a: usize| l[a - 200..a + 200].iter().map(|v| v * v).sum::<f32>();
        let ratio = energy(9600) / energy(4800);
        assert!(ratio > 0.18 && ratio < 0.26, "{ratio}");
        assert!(peak(&r) < 1e-6, "stereo mode keeps channels apart");
    }

    #[test]
    fn synced_times_follow_the_tempo() {
        // A quarter note at 120 BPM is half a second.
        let x = impulse(30_000);
        let s = [(LEFT, 11.0), (FEEDBACK, 0.0)];
        let (l, _, _) = run(&mut delay(&s), &x, &x, &[]);
        let (i, _) = loudest(&l, 100, l.len());
        assert!((i as i32 - 24_000).abs() <= 1, "{i}");
    }

    #[test]
    fn ping_pong_alternates_sides() {
        let x = impulse(20_000);
        let s = [(SYNC, 0.0), (LEFT_MS, 0.1), (MODE, 1.0), (FEEDBACK, 0.7)];
        let (l, r, _) = run(&mut delay(&s), &x, &vec![0.0; x.len()], &[]);
        assert!(loudest(&l, 4000, 5600).1 > 0.3 && loudest(&r, 4000, 5600).1 < 1e-3);
        assert!(loudest(&r, 9000, 10_400).1 > 0.15 && loudest(&l, 9000, 10_400).1 < 1e-3);
    }

    #[test]
    fn freeze_holds_the_loop() {
        let mut x = sine(300.0, 0.3, 0.5);
        x.extend(std::iter::repeat_n(0.0, 96_000));
        let freeze = FREEZE as u32;
        let (l, _, s) = run(
            &mut delay(&[(SYNC, 0.0), (LEFT_MS, 0.25), (FEEDBACK, 0.2)]),
            &x,
            &x,
            &[(14_000, freeze, 1.0)],
        );
        assert!(rms(&l[100_000..]) > 0.1, "{}", rms(&l[100_000..]));
        assert_eq!(s, ProcessStatus::Continue);
    }

    #[test]
    fn changing_the_time_does_not_click() {
        let x = sine(200.0, 1.0, 0.5);
        let t = LEFT_MS as u32;
        let (l, _, _) = run(
            &mut delay(&[(SYNC, 0.0), (LEFT_MS, 0.05), (MIX, 1.0)]),
            &x,
            &x,
            &[(20_000, t, 0.9)],
        );
        let jump = l
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(jump < 0.1, "{jump}");
    }

    #[test]
    fn ducking_lowers_echoes_under_the_input() {
        let x = sine(300.0, 1.0, 0.5);
        let s = [(SYNC, 0.0), (LEFT_MS, 0.05), (MIX, 1.0), (FEEDBACK, 0.0)];
        let (plain, _, _) = run(&mut delay(&s), &x, &x, &[]);
        let (ducked, _, _) = run(
            &mut delay(&[s[0], s[1], s[2], s[3], (DUCK, 1.0)]),
            &x,
            &x,
            &[],
        );
        assert!(rms(&ducked[24_000..]) < 0.25 * rms(&plain[24_000..]));
    }

    #[test]
    fn sleeps_after_the_last_echo() {
        let mut x = impulse(48_000 * 4);
        x[1] = 0.5;
        let s = [(SYNC, 0.0), (LEFT_MS, 0.2), (FEEDBACK, 0.25)];
        let (_, _, st) = run(&mut delay(&s), &x, &x, &[]);
        assert_eq!(st, ProcessStatus::Sleep);
        let x = impulse(48_000);
        let (_, _, st) = run(&mut delay(&s), &x, &x, &[]);
        assert_eq!(st, ProcessStatus::Continue, "echoes still ringing");
    }

    #[test]
    fn survives_random_settings_without_allocating() {
        survives_random_settings(|| Box::new(Delay::new()), PARAMS);
    }
}
