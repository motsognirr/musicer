//! "Compressor" (spec §7.10): threshold, ratio and soft knee, attack and
//! release, peak or RMS detection, stereo link, a high-pass filter on the
//! detector, makeup (manual or automatic) and dry/wet mix.
//!
//! The level detector and gain computer work in decibels; gain reduction
//! is smoothed with separate attack and release time constants.

use crate::fx::{self, Effect, Params, ramp};
use musicer_dsp::{Svf, SvfCoefs, db_to_gain};
use musicer_engine_api::{
    DeviceDescriptor, DeviceRole, ParamDesc, ParamGroup, ParamMapping as M, ProcessConfig,
    ProcessContext, ProcessStatus, Processor, const_param_index,
};
use std::f32::consts::FRAC_1_SQRT_2;

pub const TYPE_ID: &str = "musicer.compressor";

const OFF_ON: &[&str] = &["Off", "On"];
pub const DETECTION: &[&str] = &["Peak", "RMS"];

pub static PARAMS: &[ParamDesc] = &[
    ParamDesc {
        key: "threshold",
        name: "Threshold",
        default: -18.0,
        mapping: M::Decibels {
            min: -60.0,
            max: 0.0,
        },
        unit: "dB",
    },
    ParamDesc {
        key: "ratio",
        name: "Ratio",
        default: 4.0,
        mapping: M::Exponential {
            min: 1.0,
            max: 20.0,
        },
        unit: ":1",
    },
    ParamDesc {
        key: "knee",
        name: "Knee",
        default: 6.0,
        mapping: M::Linear {
            min: 0.0,
            max: 24.0,
        },
        unit: "dB",
    },
    ParamDesc {
        key: "time.attack",
        name: "Attack",
        default: 0.01,
        mapping: M::Exponential {
            min: 0.000_05,
            max: 0.2,
        },
        unit: "s",
    },
    ParamDesc {
        key: "time.release",
        name: "Release",
        default: 0.15,
        mapping: M::Exponential {
            min: 0.005,
            max: 3.0,
        },
        unit: "s",
    },
    ParamDesc {
        key: "detect.mode",
        name: "Detection",
        default: 0.0,
        mapping: M::Choice(DETECTION),
        unit: "",
    },
    ParamDesc {
        key: "detect.link",
        name: "Stereo link",
        default: 1.0,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
    ParamDesc {
        key: "detect.hpf",
        name: "Sidechain HP",
        default: 20.0,
        mapping: M::Exponential {
            min: 20.0,
            max: 1000.0,
        },
        unit: "Hz",
    },
    ParamDesc {
        key: "out.makeup",
        name: "Makeup",
        default: 0.0,
        mapping: M::Linear {
            min: -12.0,
            max: 24.0,
        },
        unit: "dB",
    },
    ParamDesc {
        key: "out.auto",
        name: "Auto makeup",
        default: 0.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "out.mix",
        name: "Mix",
        default: 1.0,
        mapping: M::Linear { min: 0.0, max: 1.0 },
        unit: "%",
    },
];

const N: usize = PARAMS.len();
const THRESHOLD: usize = const_param_index(PARAMS, "threshold");
const RATIO: usize = const_param_index(PARAMS, "ratio");
const KNEE: usize = const_param_index(PARAMS, "knee");
const ATTACK: usize = const_param_index(PARAMS, "time.attack");
const RELEASE: usize = const_param_index(PARAMS, "time.release");
const MODE: usize = const_param_index(PARAMS, "detect.mode");
const LINK: usize = const_param_index(PARAMS, "detect.link");
const HPF: usize = const_param_index(PARAMS, "detect.hpf");
const MAKEUP: usize = const_param_index(PARAMS, "out.makeup");
const AUTO: usize = const_param_index(PARAMS, "out.auto");
const MIX: usize = const_param_index(PARAMS, "out.mix");

pub static DESCRIPTOR: DeviceDescriptor = DeviceDescriptor {
    type_id: TYPE_ID,
    name: "Compressor",
    version: 1,
    role: DeviceRole::Effect,
    params: PARAMS,
    groups: &[
        ParamGroup {
            name: "Curve",
            prefixes: &["threshold", "ratio", "knee"],
            columns: 0,
        },
        ParamGroup {
            name: "Timing",
            prefixes: &["time."],
            columns: 0,
        },
        ParamGroup {
            name: "Detector",
            prefixes: &["detect."],
            columns: 0,
        },
        ParamGroup {
            name: "Output",
            prefixes: &["out."],
            columns: 0,
        },
    ],
};

/// RMS averaging time.
const RMS_SECONDS: f32 = 0.01;
/// Detector floor.
const FLOOR_DB: f32 = -120.0;

/// The static curve: output level for an input level (both in dB).
#[derive(Clone, Copy, Debug)]
pub struct Curve {
    pub threshold: f32,
    pub ratio: f32,
    pub knee: f32,
}

impl Curve {
    #[inline]
    pub fn output_db(&self, x: f32) -> f32 {
        let (t, r, w) = (self.threshold, self.ratio.max(1.0), self.knee);
        let over = x - t;
        if 2.0 * over < -w {
            x
        } else if 2.0 * over <= w && w > 0.0 {
            let a = over + 0.5 * w;
            x + (1.0 / r - 1.0) * a * a / (2.0 * w)
        } else {
            t + over / r
        }
    }

    /// Makeup that brings a full-scale signal back halfway to 0 dB.
    pub fn auto_makeup(&self) -> f32 {
        -0.5 * self.output_db(0.0).min(0.0)
    }

    /// The curve for a set of normalized parameter values, for drawing.
    pub fn from_normalized(normalized: &[f32]) -> Self {
        let v = |i: usize| PARAMS[i].mapping.to_plain(normalized[i]);
        Self {
            threshold: v(THRESHOLD),
            ratio: v(RATIO),
            knee: v(KNEE),
        }
    }
}

pub struct Compressor {
    params: Params<N>,
    sample_rate: f32,
    hpf: [Svf; 2],
    /// Mean squares for RMS detection.
    ms: [f32; 2],
    /// Smoothed gain reduction per channel, in dB (≤ 0).
    reduction: [f32; 2],
    /// Makeup and mix at the end of the last chunk.
    out: (f32, f32),
    rms_coef: f32,
}

impl Default for Compressor {
    fn default() -> Self {
        Self::new()
    }
}

impl Compressor {
    pub fn new() -> Self {
        Self {
            params: Params::new(PARAMS),
            sample_rate: 48_000.0,
            hpf: [Svf::default(); 2],
            ms: [0.0; 2],
            reduction: [0.0; 2],
            out: (1.0, 1.0),
            rms_coef: 0.0,
        }
    }

    fn curve(&self) -> Curve {
        Curve {
            threshold: self.params.get(THRESHOLD),
            ratio: self.params.get(RATIO),
            knee: self.params.get(KNEE),
        }
    }

    fn target_out(&self) -> (f32, f32) {
        let mut makeup = self.params.get(MAKEUP);
        if self.params.on(AUTO) {
            makeup += self.curve().auto_makeup();
        }
        (db_to_gain(makeup), self.params.get(MIX))
    }

    /// Current gain reduction in dB (≤ 0), the larger of the two channels.
    pub fn gain_reduction_db(&self) -> f32 {
        self.reduction[0].min(self.reduction[1])
    }

    fn coef(&self, seconds: f32) -> f32 {
        (-1.0 / (seconds.max(1e-6) * self.sample_rate)).exp()
    }
}

impl Effect for Compressor {
    fn param(&mut self, index: u32, value: f32) {
        self.params.set(index, value);
    }

    fn chunk(&mut self, inp: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let n = inp[0].len();
        self.params.glide(n);
        let curve = self.curve();
        let attack = self.coef(self.params.get(ATTACK));
        let release = self.coef(self.params.get(RELEASE));
        let rms = self.params.choice(MODE) == 1;
        let link = self.params.get(LINK);
        let hpf = SvfCoefs::with_q(self.params.get(HPF), FRAC_1_SQRT_2, self.sample_rate);
        let (from, to) = (self.out, self.target_out());
        let [out_l, out_r] = out;
        for i in 0..n {
            let x = [inp[0][i], inp[1][i]];
            let mut level = [0.0f32; 2];
            for c in 0..2 {
                let d = self.hpf[c].process(&hpf, x[c]).high;
                level[c] = if rms {
                    self.ms[c] += (1.0 - self.rms_coef) * (d * d - self.ms[c]);
                    10.0 * self.ms[c].max(1e-12).log10()
                } else {
                    20.0 * d.abs().max(1e-6).log10()
                };
                level[c] = level[c].max(FLOOR_DB);
            }
            let linked = level[0].max(level[1]);
            let makeup = ramp(from.0, to.0, i, n);
            let mix = ramp(from.1, to.1, i, n);
            let mut y = [0.0f32; 2];
            for c in 0..2 {
                let lev = level[c] + link * (linked - level[c]);
                let target = curve.output_db(lev) - lev;
                let r = &mut self.reduction[c];
                let k = if target < *r { attack } else { release };
                *r = target + k * (*r - target);
                let wet = x[c] * db_to_gain(*r) * makeup;
                y[c] = x[c] + mix * (wet - x[c]);
            }
            out_l[i] = y[0];
            out_r[i] = y[1];
        }
        self.out = to;
    }

    fn tail_done(&self) -> bool {
        self.reduction[0] > -0.05 && self.reduction[1] > -0.05
    }

    fn busy(&self) -> bool {
        self.params.is_gliding()
    }
}

impl Processor for Compressor {
    fn activate(&mut self, config: &ProcessConfig) {
        self.sample_rate = config.sample_rate as f32;
        self.params.activate(self.sample_rate);
        self.hpf = [Svf::default(); 2];
        self.ms = [0.0; 2];
        self.reduction = [0.0; 2];
        self.rms_coef = self.coef(RMS_SECONDS);
        self.out = self.target_out();
    }

    fn set_param(&mut self, index: u32, value: f32) {
        self.params.set_now(index, value);
        self.out = self.target_out();
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        fx::process(self, ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::testing::*;

    fn comp(settings: &[(usize, f32)]) -> Compressor {
        let mut c = Compressor::new();
        for &(i, plain) in settings {
            c.set_param(i as u32, PARAMS[i].mapping.to_normalized(plain));
        }
        c.activate(&config());
        c
    }

    #[test]
    fn curve_has_threshold_ratio_and_knee() {
        let hard = Curve {
            threshold: -20.0,
            ratio: 4.0,
            knee: 0.0,
        };
        assert_eq!(hard.output_db(-30.0), -30.0);
        assert_eq!(hard.output_db(-20.0), -20.0);
        assert_eq!(hard.output_db(0.0), -15.0);
        let soft = Curve { knee: 10.0, ..hard };
        assert_eq!(soft.output_db(-30.0), -30.0);
        assert!((soft.output_db(0.0) + 15.0).abs() < 1e-5);
        // Inside the knee the curve bends smoothly between the two lines.
        let mid = soft.output_db(-20.0);
        assert!(mid < -20.0 && mid > -21.0, "{mid}");
        assert!((hard.auto_makeup() - 7.5).abs() < 1e-5);
    }

    #[test]
    fn loud_signals_are_reduced_by_the_ratio() {
        // A -6 dBFS sine, threshold -30, ratio 4, hard knee, peak detection.
        let x = sine(200.0, 1.0, 0.5);
        let mut c = comp(&[(THRESHOLD, -30.0), (RATIO, 4.0), (KNEE, 0.0)]);
        let (l, _, _) = run(&mut c, &x, &x, &[]);
        let tail = x.len() / 2;
        let out_peak = db(peak(&l[tail..]));
        // -6 is 24 dB over; 4:1 leaves 6 dB over: -24 dBFS.
        assert!((out_peak + 24.0).abs() < 1.5, "{out_peak}");
        assert!(c.gain_reduction_db() < -15.0);
    }

    #[test]
    fn quiet_signals_pass_unchanged() {
        let x = sine(200.0, 0.3, 0.01);
        let (l, _, _) = run(&mut comp(&[]), &x, &x, &[]);
        for i in 0..x.len() {
            assert!((l[i] - x[i]).abs() < 1e-5);
        }
    }

    #[test]
    fn attack_and_release_take_their_time() {
        let mut x = sine(1000.0, 1.2, 0.01);
        let loud = sine(1000.0, 0.2, 0.9);
        x[9600..9600 + loud.len()].copy_from_slice(&loud);
        let mut c = comp(&[
            (THRESHOLD, -30.0),
            (RATIO, 10.0),
            (ATTACK, 0.02),
            (RELEASE, 0.1),
        ]);
        let (l, _, _) = run(&mut c, &x, &x, &[]);
        // Right after the step the gain has not yet come down...
        assert!(peak(&l[9600..9700]) > 0.5);
        // ...but 100 ms later it has.
        assert!(peak(&l[14_400..14_600]) < 0.25);
        // After the loud part the gain recovers over the release (in dB,
        // so from deep reduction it takes several time constants).
        let quiet_after = peak(&l[19_300..19_400]) / 0.01;
        assert!(quiet_after < 0.5, "{quiet_after}");
        assert!(peak(&l[55_000..55_200]) / 0.01 > 0.95);
    }

    #[test]
    fn unlinked_channels_compress_separately() {
        let loud = sine(200.0, 0.5, 0.9);
        let quiet = sine(200.0, 0.5, 0.05);
        let s = [(THRESHOLD, -20.0), (RATIO, 8.0)];
        let (_, r, _) = run(&mut comp(&s), &loud, &quiet, &[]);
        assert!(peak(&r[12_000..]) < 0.02);
        let (_, r, _) = run(&mut comp(&[s[0], s[1], (LINK, 0.0)]), &loud, &quiet, &[]);
        assert!((peak(&r[12_000..]) - 0.05).abs() < 0.002);
    }

    #[test]
    fn mix_blends_in_the_dry_signal() {
        let x = sine(200.0, 0.5, 0.9);
        let s = [(THRESHOLD, -40.0), (RATIO, 20.0), (MIX, 0.0)];
        let (l, _, _) = run(&mut comp(&s), &x, &x, &[]);
        assert!((peak(&l) - 0.9).abs() < 1e-3);
    }

    #[test]
    fn rms_and_sidechain_filter() {
        let x = sine(50.0, 0.5, 0.9);
        let s = [(THRESHOLD, -30.0), (RATIO, 10.0), (MODE, 1.0)];
        let (l, _, _) = run(&mut comp(&s), &x, &x, &[]);
        assert!(peak(&l[12_000..]) < 0.2);
        // A high-passed detector hardly hears 50 Hz.
        let (l, _, _) = run(&mut comp(&[s[0], s[1], (HPF, 1000.0)]), &x, &x, &[]);
        assert!(peak(&l[12_000..]) > 0.6);
    }

    #[test]
    fn sleeps_once_released() {
        let mut x = sine(200.0, 0.2, 0.9);
        x.extend(std::iter::repeat_n(0.0, 2 * 48_000));
        let (_, _, s) = run(&mut comp(&[(THRESHOLD, -40.0)]), &x, &x, &[]);
        assert_eq!(s, ProcessStatus::Sleep);
    }

    #[test]
    fn survives_random_settings_without_allocating() {
        survives_random_settings(|| Box::new(Compressor::new()), PARAMS);
    }
}
