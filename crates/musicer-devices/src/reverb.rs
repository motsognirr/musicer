//! "Reverb" (spec §7.10): an algorithmic reverb built on an eight-line
//! feedback delay network, with room, hall and plate modes, pre-delay,
//! early reflections, size, decay time, damping, input diffusion,
//! modulation and freeze.
//!
//! Signal path: input low cut → pre-delay → (early reflection taps) and
//! (four all-pass diffusers per channel → the delay network). The network
//! mixes its lines with a Hadamard matrix; each line has a gain for the
//! decay time and a low-pass for damping.

use crate::delay::{Line, mix_gains};
use crate::fx::{self, Effect, Params, QUIET, ramp};
use musicer_dsp::{Svf, SvfCoefs, db_to_gain};
use musicer_engine_api::{
    DeviceDescriptor, DeviceRole, ParamDesc, ParamGroup, ParamMapping as M, ProcessConfig,
    ProcessContext, ProcessStatus, Processor, const_param_index,
};
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

pub const TYPE_ID: &str = "musicer.reverb";

const OFF_ON: &[&str] = &["Off", "On"];
pub const MODES: &[&str] = &["Room", "Hall", "Plate"];

const LINES: usize = 8;
const MAX_PREDELAY: f32 = 0.25;
/// Size scales delay lengths from this...
const MIN_SCALE: f32 = 0.4;
/// ...to this.
const MAX_SCALE: f32 = 1.6;
/// Line modulation at full depth.
const MOD_SECONDS: f32 = 0.000_3;

/// What sets the modes apart.
struct Space {
    /// Network delay lengths at size 50 % (scale 1).
    lines_ms: [f32; LINES],
    /// Early reflection level.
    early: f32,
    /// Extra input diffusion.
    diffusion: f32,
}

const SPACES: [Space; 3] = [
    Space {
        lines_ms: [11.3, 13.1, 15.7, 17.9, 20.3, 23.3, 25.9, 29.1],
        early: 1.0,
        diffusion: 0.8,
    },
    Space {
        lines_ms: [31.7, 37.1, 41.9, 47.3, 53.1, 59.3, 66.7, 73.9],
        early: 0.6,
        diffusion: 0.9,
    },
    Space {
        lines_ms: [13.7, 17.3, 21.1, 25.3, 29.9, 33.7, 38.3, 43.1],
        early: 0.0,
        diffusion: 1.0,
    },
];

/// Diffuser lengths per channel.
const DIFFUSER_MS: [[f32; 4]; 2] = [[4.77, 3.60, 12.73, 9.31], [4.98, 3.79, 12.13, 8.93]];
/// Early reflection taps per channel (ms at scale 1) and their gains.
const TAPS_MS: [[f32; 8]; 2] = [
    [4.3, 7.9, 11.3, 16.9, 21.7, 27.1, 33.1, 41.3],
    [5.1, 8.7, 12.9, 15.3, 23.9, 29.3, 35.9, 39.7],
];
const TAP_GAINS: [f32; 8] = [0.84, -0.71, 0.62, -0.53, 0.45, -0.38, 0.31, -0.25];
const LFO_HZ: [f32; LINES] = [0.31, 0.47, 0.59, 0.73, 0.83, 0.97, 1.09, 1.23];

pub static PARAMS: &[ParamDesc] = &[
    ParamDesc {
        key: "space.mode",
        name: "Mode",
        default: 1.0,
        mapping: M::Choice(MODES),
        unit: "",
    },
    ParamDesc {
        key: "space.size",
        name: "Size",
        default: 0.5,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "space.predelay",
        name: "Pre-delay",
        default: 0.02,
        mapping: M::Linear {
            min: 0.0,
            max: MAX_PREDELAY,
        },
        unit: "s",
    },
    ParamDesc {
        key: "tail.decay",
        name: "Decay",
        default: 2.0,
        mapping: M::Exponential {
            min: 0.2,
            max: 20.0,
        },
        unit: "s",
    },
    ParamDesc {
        key: "tail.diffusion",
        name: "Diffusion",
        default: 0.75,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "tail.mod",
        name: "Modulation",
        default: 0.3,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "tail.freeze",
        name: "Freeze",
        default: 0.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "tone.lowcut",
        name: "Low cut",
        default: 100.0,
        mapping: M::Exponential {
            min: 20.0,
            max: 1000.0,
        },
        unit: "Hz",
    },
    ParamDesc {
        key: "tone.damping",
        name: "Damping",
        default: 6000.0,
        mapping: M::Exponential {
            min: 1000.0,
            max: 20_000.0,
        },
        unit: "Hz",
    },
    ParamDesc {
        key: "out.balance",
        name: "Early/late",
        default: 0.5,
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
const MODE: usize = const_param_index(PARAMS, "space.mode");
const SIZE: usize = const_param_index(PARAMS, "space.size");
const PREDELAY: usize = const_param_index(PARAMS, "space.predelay");
const DECAY: usize = const_param_index(PARAMS, "tail.decay");
const DIFFUSION: usize = const_param_index(PARAMS, "tail.diffusion");
const MODULATION: usize = const_param_index(PARAMS, "tail.mod");
const FREEZE: usize = const_param_index(PARAMS, "tail.freeze");
const LOWCUT: usize = const_param_index(PARAMS, "tone.lowcut");
const DAMPING: usize = const_param_index(PARAMS, "tone.damping");
const BALANCE: usize = const_param_index(PARAMS, "out.balance");
const WIDTH: usize = const_param_index(PARAMS, "out.width");
const MIX: usize = const_param_index(PARAMS, "out.mix");
const GAIN: usize = const_param_index(PARAMS, "out.gain");

pub static DESCRIPTOR: DeviceDescriptor = DeviceDescriptor {
    type_id: TYPE_ID,
    name: "Reverb",
    version: 1,
    role: DeviceRole::Effect,
    params: PARAMS,
    groups: &[
        ParamGroup {
            name: "Space",
            prefixes: &["space."],
            columns: 0,
        },
        ParamGroup {
            name: "Tail",
            prefixes: &["tail."],
            columns: 0,
        },
        ParamGroup {
            name: "Tone",
            prefixes: &["tone."],
            columns: 0,
        },
        ParamGroup {
            name: "Output",
            prefixes: &["out."],
            columns: 0,
        },
    ],
};

/// A Schroeder all-pass with a fixed length.
struct Allpass {
    line: Line,
    len: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self {
            line: Line::new(len + 2),
            len: len.max(1),
        }
    }

    #[inline]
    fn process(&mut self, x: f32, g: f32) -> f32 {
        let d = self.line.read_linear(self.len as f32);
        let w = x + g * d;
        self.line.push(w);
        d - g * w
    }
}

/// In-place Hadamard transform of eight values, scaled to keep energy.
#[inline]
fn hadamard(x: &mut [f32; LINES]) {
    let mut h = 1;
    while h < LINES {
        let mut i = 0;
        while i < LINES {
            for j in i..i + h {
                let (a, b) = (x[j], x[j + h]);
                x[j] = a + b;
                x[j + h] = a - b;
            }
            i += 2 * h;
        }
        h *= 2;
    }
    let s = 1.0 / (LINES as f32).sqrt();
    for v in x.iter_mut() {
        *v *= s;
    }
}

pub struct Reverb {
    params: Params<N>,
    sample_rate: f32,
    lowcut: [Svf; 2],
    pre: [Line; 2],
    diffusers: [[Allpass; 4]; 2],
    lines: [Line; LINES],
    damp: [f32; LINES],
    lfo: [f32; LINES],
    /// Line modulation offsets at the end of the last chunk.
    mods: [f32; LINES],
    /// Smoothed size scale and pre-delay (in samples).
    scale: f32,
    predelay: f32,
    smooth_coef: f32,
    /// Dry, wet, early and late gains and the output gain at the end of the
    /// last chunk.
    gains: [f32; 5],
    /// Samples since anything audible entered the network.
    quiet: usize,
    tail_window: usize,
}

impl Default for Reverb {
    fn default() -> Self {
        Self::new()
    }
}

impl Reverb {
    pub fn new() -> Self {
        let empty = || Line::new(4);
        Self {
            params: Params::new(PARAMS),
            sample_rate: 48_000.0,
            lowcut: [Svf::default(); 2],
            pre: [empty(), empty()],
            diffusers: std::array::from_fn(|_| std::array::from_fn(|_| Allpass::new(4))),
            lines: std::array::from_fn(|_| empty()),
            damp: [0.0; LINES],
            lfo: [0.0; LINES],
            mods: [0.0; LINES],
            scale: 1.0,
            predelay: 0.0,
            smooth_coef: 0.0,
            gains: [1.0, 0.0, 0.0, 0.0, 1.0],
            quiet: usize::MAX / 2,
            tail_window: 0,
        }
    }

    fn target_scale(&self) -> f32 {
        MIN_SCALE + (MAX_SCALE - MIN_SCALE) * self.params.get(SIZE)
    }

    fn space(&self) -> &'static Space {
        &SPACES[self.params.choice(MODE).min(SPACES.len() - 1)]
    }

    fn target_gains(&self) -> [f32; 5] {
        let (dry, wet) = mix_gains(self.params.get(MIX));
        let b = self.params.get(BALANCE);
        let early = (2.0 * (1.0 - b)).min(1.0) * self.space().early;
        let late = (2.0 * b).min(1.0);
        [dry, wet, early, late, db_to_gain(self.params.get(GAIN))]
    }
}

impl Effect for Reverb {
    fn param(&mut self, index: u32, value: f32) {
        self.params.set(index, value);
    }

    fn chunk(&mut self, inp: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let n = inp[0].len();
        self.params.glide(n);
        let p = &self.params;
        let sr = self.sample_rate;
        let space = self.space();
        let freeze = p.on(FREEZE);
        let lowcut = SvfCoefs::with_q(p.get(LOWCUT), FRAC_1_SQRT_2, sr);
        let diffusion = p.get(DIFFUSION) * space.diffusion;
        let (g1, g2) = (0.75 * diffusion, 0.625 * diffusion);
        let damp = if freeze {
            1.0
        } else {
            1.0 - (-TAU * p.get(DAMPING) / sr).exp()
        };
        // Per-line decay gains for the chunk's size.
        let rt60 = p.get(DECAY);
        let mut base = [0.0f32; LINES];
        let mut feedback = [1.0f32; LINES];
        for i in 0..LINES {
            base[i] = space.lines_ms[i] * 0.001 * sr;
            if !freeze {
                let seconds = base[i] * self.scale / sr;
                feedback[i] = 10f32.powf(-3.0 * seconds / rt60);
            }
        }
        // Line modulation: values at the end of this chunk, ramped from the
        // last ones.
        let depth = if freeze {
            0.0
        } else {
            p.get(MODULATION) * MOD_SECONDS * sr
        };
        let mut mods_to = [0.0f32; LINES];
        for i in 0..LINES {
            self.lfo[i] = (self.lfo[i] + LFO_HZ[i] * n as f32 / sr).fract();
            mods_to[i] = depth * (1.0 + (TAU * self.lfo[i]).sin());
        }
        let mods_from = self.mods;
        let target_scale = self.target_scale();
        let target_pre = p.get(PREDELAY) * sr;
        let width = p.get(WIDTH);
        let from = self.gains;
        let to = self.target_gains();
        let input_gain = if freeze { 0.0 } else { 1.0 };
        let [out_l, out_r] = out;
        for s in 0..n {
            self.scale += self.smooth_coef * (target_scale - self.scale);
            self.predelay += self.smooth_coef * (target_pre - self.predelay);
            let mut early = [0.0f32; 2];
            let mut diffused = [0.0f32; 2];
            let mut loud = 0.0f32;
            for c in 0..2 {
                let x = input_gain * self.lowcut[c].process(&lowcut, inp[c][s]).high;
                self.pre[c].push(x);
                loud = loud.max(x.abs());
                let pre = 1.0 + self.predelay;
                for (t, g) in TAPS_MS[c].iter().zip(TAP_GAINS) {
                    early[c] += g * self.pre[c].read_linear(pre + t * 0.001 * sr * self.scale);
                }
                let mut d = self.pre[c].read_linear(pre);
                for (k, ap) in self.diffusers[c].iter_mut().enumerate() {
                    d = ap.process(d, if k < 2 { g1 } else { g2 });
                }
                diffused[c] = d;
            }
            for i in 0..LINES {
                let m = ramp(mods_from[i], mods_to[i], s, n);
                let v = self.lines[i].read_linear(base[i] * self.scale + m + 1.0);
                self.damp[i] += damp * (v - self.damp[i]);
            }
            let y = self.damp;
            let mut v = y;
            hadamard(&mut v);
            for i in 0..LINES {
                let sign = if i & 2 == 0 { 1.0 } else { -1.0 };
                let w = 0.5 * sign * diffused[i & 1] + feedback[i] * v[i];
                self.lines[i].push(w);
                loud = loud.max(w.abs());
            }
            if loud < QUIET {
                self.quiet = self.quiet.saturating_add(1);
            } else {
                self.quiet = 0;
            }
            let late_l = 0.5 * (y[0] - y[1] + y[2] - y[3] + y[4] - y[5] + y[6] - y[7]);
            let late_r = 0.5 * (y[0] + y[1] - y[2] - y[3] + y[4] + y[5] - y[6] - y[7]);
            let e = ramp(from[2], to[2], s, n) * 0.5;
            let l = ramp(from[3], to[3], s, n);
            let wet_l = e * early[0] + l * late_l;
            let wet_r = e * early[1] + l * late_r;
            let m = 0.5 * (wet_l + wet_r);
            let side = 0.5 * (wet_l - wet_r) * width;
            let wet = ramp(from[1], to[1], s, n);
            let dry = ramp(from[0], to[0], s, n);
            let g = ramp(from[4], to[4], s, n);
            out_l[s] = (dry * inp[0][s] + wet * (m + side)) * g;
            out_r[s] = (dry * inp[1][s] + wet * (m - side)) * g;
        }
        self.mods = mods_to;
        self.gains = to;
    }

    fn tail_done(&self) -> bool {
        !self.params.on(FREEZE) && self.quiet > self.tail_window
    }

    fn busy(&self) -> bool {
        self.params.is_gliding()
    }
}

impl Processor for Reverb {
    fn activate(&mut self, config: &ProcessConfig) {
        let sr = config.sample_rate as f32;
        self.sample_rate = sr;
        self.params.activate(sr);
        let ms = |v: f32| (v * 0.001 * sr) as usize;
        let longest_tap = TAPS_MS.iter().flatten().fold(0.0f32, |a, &b| a.max(b));
        let pre_len = (MAX_PREDELAY * sr) as usize + ms(longest_tap * MAX_SCALE) + 8;
        self.pre = [Line::new(pre_len), Line::new(pre_len)];
        for (c, row) in self.diffusers.iter_mut().enumerate() {
            for (k, ap) in row.iter_mut().enumerate() {
                *ap = Allpass::new(ms(DIFFUSER_MS[c][k]));
            }
        }
        let longest = SPACES
            .iter()
            .flat_map(|s| s.lines_ms)
            .fold(0.0f32, f32::max);
        let line_len = ms(longest * MAX_SCALE) + (2.0 * MOD_SECONDS * sr) as usize + 8;
        for l in &mut self.lines {
            *l = Line::new(line_len);
        }
        self.lowcut = [Svf::default(); 2];
        self.damp = [0.0; LINES];
        self.lfo = std::array::from_fn(|i| i as f32 / LINES as f32);
        self.mods = [0.0; LINES];
        self.scale = self.target_scale();
        self.predelay = self.params.get(PREDELAY) * sr;
        self.smooth_coef = 1.0 - (-1.0 / (0.1 * sr)).exp();
        self.gains = self.target_gains();
        self.quiet = usize::MAX / 2;
        self.tail_window = pre_len + line_len + ms(40.0);
    }

    fn set_param(&mut self, index: u32, value: f32) {
        self.params.set_now(index, value);
        self.scale = self.target_scale();
        self.predelay = self.params.get(PREDELAY) * self.sample_rate;
        self.gains = self.target_gains();
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        fx::process(self, ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::testing::*;

    fn reverb(settings: &[(usize, f32)]) -> Reverb {
        let mut r = Reverb::new();
        for &(i, plain) in settings {
            r.set_param(i as u32, PARAMS[i].mapping.to_normalized(plain));
        }
        r.activate(&config());
        r
    }

    /// Time for the tail's level to fall by 30 dB, doubled (an RT60
    /// estimate that ignores the noise floor).
    fn rt60(out: &[f32], from: usize) -> f32 {
        let win = 2400;
        let level = |a: usize| db(rms(&out[a..a + win]));
        let start = level(from);
        let mut t = from;
        while t + win < out.len() && level(t) > start - 30.0 {
            t += win / 4;
        }
        2.0 * (t - from) as f32 / SR as f32
    }

    #[test]
    fn decay_time_is_close_to_the_setting() {
        for (mode, decay) in [(0.0, 1.0), (1.0, 2.5), (2.0, 4.0)] {
            let x = burst(0.2, decay + 2.0);
            let s = [(MODE, mode), (DECAY, decay), (MIX, 1.0), (BALANCE, 1.0)];
            let (l, _, _) = run(&mut reverb(&s), &x, &x, &[]);
            let measured = rt60(&l, (0.3 * SR) as usize);
            assert!(
                (measured / decay - 1.0).abs() < 0.25,
                "mode {mode}: {measured} s for {decay} s"
            );
        }
    }

    #[test]
    fn pre_delay_holds_back_the_wet_signal() {
        let mut x = vec![0.0; 24_000];
        x[0] = 1.0;
        let s = [(PREDELAY, 0.1), (MIX, 1.0)];
        let (l, r, _) = run(&mut reverb(&s), &x, &x, &[]);
        assert!(peak(&l[..4700]) < 1e-6 && peak(&r[..4700]) < 1e-6);
        assert!(peak(&l[4800..12_000]) > 1e-3);
    }

    #[test]
    fn output_is_stereo_and_stays_in_range() {
        let x = burst(1.0, 2.0);
        let (l, r, _) = run(&mut reverb(&[(MIX, 1.0)]), &x, &x, &[]);
        let diff: Vec<f32> = l.iter().zip(&r).map(|(a, b)| a - b).collect();
        assert!(rms(&diff) > 0.2 * rms(&l), "a mono input gives a wide tail");
        assert!(peak(&l) < 2.0 && peak(&r) < 2.0);
        assert!(rms(&l[..48_000]) > 0.05, "{}", rms(&l[..48_000]));
        let (l, r, _) = run(&mut reverb(&[(MIX, 1.0), (WIDTH, 0.0)]), &x, &x, &[]);
        assert!(l.iter().zip(&r).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn freeze_sustains_and_mutes_the_input() {
        let mut x = burst(0.5, 4.0);
        let t = x.len() / 2;
        x[t..].fill(0.4);
        let (l, _, st) = run(
            &mut reverb(&[(MIX, 1.0), (DECAY, 0.5)]),
            &x,
            &x,
            &[(24_000, FREEZE as u32, 1.0)],
        );
        let early = rms(&l[48_000..72_000]);
        let late = rms(&l[150_000..]);
        assert!(late > 0.5 * early, "{early} {late}");
        assert_eq!(st, ProcessStatus::Continue);
    }

    #[test]
    fn sleeps_after_the_tail() {
        let x = burst(0.1, 4.0);
        let (_, _, st) = run(&mut reverb(&[(DECAY, 0.5)]), &x, &x, &[]);
        assert_eq!(st, ProcessStatus::Sleep);
        let x = burst(0.1, 1.0);
        let (_, _, st) = run(&mut reverb(&[(DECAY, 5.0)]), &x, &x, &[]);
        assert_eq!(st, ProcessStatus::Continue);
    }

    #[test]
    fn size_changes_do_not_click() {
        let x = sine(400.0, 2.0, 0.3);
        let events: Vec<(u32, u32, f32)> = (1..8)
            .map(|k| (k * 12_000, SIZE as u32, (k % 3) as f32 / 2.0))
            .collect();
        let (l, _, _) = run(&mut reverb(&[(MIX, 1.0)]), &x, &x, &events);
        let jump = l
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(jump < 0.2, "{jump}");
    }

    #[test]
    fn survives_random_settings_without_allocating() {
        survives_random_settings(|| Box::new(Reverb::new()), PARAMS);
    }
}
