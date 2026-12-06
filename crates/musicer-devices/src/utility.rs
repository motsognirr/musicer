//! "Utility" (spec §7.10): gain, balance, stereo width with mono bass,
//! channel routing, phase invert and a DC filter.

use crate::fx::{self, Effect, Params, ramp};
use musicer_dsp::{Svf, SvfCoefs, db_to_gain};
use musicer_engine_api::{
    DeviceDescriptor, DeviceRole, ParamDesc, ParamGroup, ParamMapping as M, ProcessConfig,
    ProcessContext, ProcessStatus, Processor, const_param_index,
};
use std::f32::consts::FRAC_1_SQRT_2;

pub const TYPE_ID: &str = "musicer.utility";

const OFF_ON: &[&str] = &["Off", "On"];
pub const CHANNEL_MODES: &[&str] = &["Stereo", "Left", "Right", "Swap"];

pub static PARAMS: &[ParamDesc] = &[
    ParamDesc {
        key: "gain",
        name: "Gain",
        default: 0.0,
        mapping: M::Linear {
            min: -36.0,
            max: 36.0,
        },
        unit: "dB",
    },
    ParamDesc {
        key: "pan",
        name: "Balance",
        default: 0.0,
        mapping: M::Linear {
            min: -1.0,
            max: 1.0,
        },
        unit: "pan",
    },
    ParamDesc {
        key: "width",
        name: "Width",
        default: 1.0,
        mapping: M::Linear { min: 0.0, max: 4.0 },
        unit: "%",
    },
    ParamDesc {
        key: "mono",
        name: "Mono",
        default: 0.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "bass.mono",
        name: "Bass mono",
        default: 0.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "bass.freq",
        name: "Below",
        default: 120.0,
        mapping: M::Exponential {
            min: 50.0,
            max: 500.0,
        },
        unit: "Hz",
    },
    ParamDesc {
        key: "chan.mode",
        name: "Channels",
        default: 0.0,
        mapping: M::Choice(CHANNEL_MODES),
        unit: "",
    },
    ParamDesc {
        key: "chan.invert_l",
        name: "Invert L",
        default: 0.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "chan.invert_r",
        name: "Invert R",
        default: 0.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
    ParamDesc {
        key: "chan.dc",
        name: "DC filter",
        default: 0.0,
        mapping: M::Choice(OFF_ON),
        unit: "",
    },
];

const N: usize = PARAMS.len();
const GAIN: usize = const_param_index(PARAMS, "gain");
const PAN: usize = const_param_index(PARAMS, "pan");
const WIDTH: usize = const_param_index(PARAMS, "width");
const MONO: usize = const_param_index(PARAMS, "mono");
const BASS_MONO: usize = const_param_index(PARAMS, "bass.mono");
const BASS_FREQ: usize = const_param_index(PARAMS, "bass.freq");
const CHAN_MODE: usize = const_param_index(PARAMS, "chan.mode");
const INVERT_L: usize = const_param_index(PARAMS, "chan.invert_l");
const INVERT_R: usize = const_param_index(PARAMS, "chan.invert_r");
const DC: usize = const_param_index(PARAMS, "chan.dc");

pub static DESCRIPTOR: DeviceDescriptor = DeviceDescriptor {
    type_id: TYPE_ID,
    name: "Utility",
    version: 1,
    role: DeviceRole::Effect,
    params: PARAMS,
    groups: &[
        ParamGroup {
            name: "Level",
            prefixes: &["gain", "pan"],
            columns: 0,
        },
        ParamGroup {
            name: "Stereo",
            prefixes: &["width", "mono", "bass."],
            columns: 0,
        },
        ParamGroup {
            name: "Channels",
            prefixes: &["chan."],
            columns: 0,
        },
    ],
};

/// Cutoff of the DC filter.
const DC_HZ: f32 = 5.0;

pub struct Utility {
    params: Params<N>,
    sample_rate: f32,
    /// Left and right gains and the side gain at the end of the last chunk.
    gains: [f32; 3],
    bass: [Svf; 2],
    dc: [(f32, f32); 2],
    dc_coef: f32,
}

impl Default for Utility {
    fn default() -> Self {
        Self::new()
    }
}

impl Utility {
    pub fn new() -> Self {
        Self {
            params: Params::new(PARAMS),
            sample_rate: 48_000.0,
            gains: [1.0, 1.0, 1.0],
            bass: [Svf::default(); 2],
            dc: [(0.0, 0.0); 2],
            dc_coef: 0.999,
        }
    }

    fn target_gains(&self) -> [f32; 3] {
        let p = &self.params;
        let g = db_to_gain(p.get(GAIN));
        let pan = p.get(PAN);
        let bl = if pan > 0.0 { 1.0 - pan } else { 1.0 };
        let br = if pan < 0.0 { 1.0 + pan } else { 1.0 };
        let sign = |i| if p.on(i) { -1.0 } else { 1.0 };
        let width = if p.on(MONO) { 0.0 } else { p.get(WIDTH) };
        [g * bl * sign(INVERT_L), g * br * sign(INVERT_R), width]
    }
}

impl Effect for Utility {
    fn param(&mut self, index: u32, value: f32) {
        self.params.set(index, value);
    }

    fn chunk(&mut self, inp: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let n = inp[0].len();
        self.params.glide(n);
        let p = &self.params;
        let to = self.target_gains();
        let from = self.gains;
        let mode = p.choice(CHAN_MODE);
        let dc = p.on(DC);
        let bass = p.on(BASS_MONO);
        let bass_coefs = SvfCoefs::with_q(p.get(BASS_FREQ), FRAC_1_SQRT_2, self.sample_rate);
        let [out_l, out_r] = out;
        for i in 0..n {
            let (mut l, mut r) = match mode {
                1 => (inp[0][i], inp[0][i]),
                2 => (inp[1][i], inp[1][i]),
                3 => (inp[1][i], inp[0][i]),
                _ => (inp[0][i], inp[1][i]),
            };
            if dc {
                let k = self.dc_coef;
                for (x, st) in [&mut l, &mut r].into_iter().zip(&mut self.dc) {
                    let y = *x - st.0 + k * st.1;
                    *st = (*x, y);
                    *x = y;
                }
            }
            let m = 0.5 * (l + r);
            let mut s = 0.5 * (l - r) * ramp(from[2], to[2], i, n);
            if bass {
                // Linkwitz-Riley high-pass: the side keeps only what is
                // above the crossover.
                let a = self.bass[0].process(&bass_coefs, s).high;
                s = self.bass[1].process(&bass_coefs, a).high;
            }
            out_l[i] = (m + s) * ramp(from[0], to[0], i, n);
            out_r[i] = (m - s) * ramp(from[1], to[1], i, n);
        }
        self.gains = to;
    }

    fn busy(&self) -> bool {
        self.params.is_gliding()
    }
}

impl Processor for Utility {
    fn activate(&mut self, config: &ProcessConfig) {
        self.sample_rate = config.sample_rate as f32;
        self.params.activate(self.sample_rate);
        self.gains = self.target_gains();
        self.bass = [Svf::default(); 2];
        self.dc = [(0.0, 0.0); 2];
        self.dc_coef = (-std::f32::consts::TAU * DC_HZ / self.sample_rate).exp();
    }

    fn set_param(&mut self, index: u32, value: f32) {
        self.params.set_now(index, value);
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

    fn utility(settings: &[(usize, f32)]) -> Utility {
        let mut u = Utility::new();
        for &(i, plain) in settings {
            u.set_param(i as u32, PARAMS[i].mapping.to_normalized(plain));
        }
        u.activate(&config());
        u
    }

    #[test]
    fn defaults_pass_audio_unchanged() {
        let x = sine(440.0, 0.1, 0.5);
        let y = sine(220.0, 0.1, 0.3);
        let (l, r, _) = run(&mut utility(&[]), &x, &y, &[]);
        for i in 0..x.len() {
            assert!((l[i] - x[i]).abs() < 1e-6 && (r[i] - y[i]).abs() < 1e-6);
        }
    }

    #[test]
    fn gain_balance_and_invert() {
        let x = sine(440.0, 0.1, 0.5);
        let (l, r, _) = run(
            &mut utility(&[(GAIN, -6.0), (PAN, 0.5), (INVERT_R, 1.0)]),
            &x,
            &x,
            &[],
        );
        let g = db_to_gain(-6.0);
        let i = 1000;
        // Balance to the right turns the left channel down.
        assert!((l[i] - x[i] * g * 0.5).abs() < 1e-5);
        assert!((r[i] + x[i] * g).abs() < 1e-5);
    }

    #[test]
    fn mono_swap_and_single_channel() {
        let x = sine(440.0, 0.05, 0.5);
        let y = sine(660.0, 0.05, 0.25);
        let (l, r, _) = run(&mut utility(&[(MONO, 1.0)]), &x, &y, &[]);
        assert!(l.iter().zip(&r).all(|(a, b)| (a - b).abs() < 1e-6));
        let (l, r, _) = run(&mut utility(&[(CHAN_MODE, 3.0)]), &x, &y, &[]);
        assert!((l[500] - y[500]).abs() < 1e-6 && (r[500] - x[500]).abs() < 1e-6);
        let (l, r, _) = run(&mut utility(&[(CHAN_MODE, 1.0)]), &x, &y, &[]);
        assert!((l[500] - x[500]).abs() < 1e-6 && (r[500] - x[500]).abs() < 1e-6);
    }

    #[test]
    fn bass_mono_keeps_only_high_side() {
        // Opposite-phase signals are all side.
        let low = sine(40.0, 0.5, 0.5);
        let neg: Vec<f32> = low.iter().map(|v| -v).collect();
        let (l, _, _) = run(&mut utility(&[(BASS_MONO, 1.0)]), &low, &neg, &[]);
        assert!(
            rms(&l[12_000..]) < 0.05 * rms(&low),
            "{}",
            rms(&l[12_000..])
        );
        let high = sine(2000.0, 0.2, 0.5);
        let neg: Vec<f32> = high.iter().map(|v| -v).collect();
        let (l, _, _) = run(&mut utility(&[(BASS_MONO, 1.0)]), &high, &neg, &[]);
        assert!((rms(&l[4800..]) / rms(&high) - 1.0).abs() < 0.02);
    }

    #[test]
    fn dc_filter_removes_offset() {
        let x = vec![0.5; 48_000];
        let (l, _, _) = run(&mut utility(&[(DC, 1.0)]), &x, &x, &[]);
        assert!(l[47_000].abs() < 1e-3);
    }

    #[test]
    fn gain_changes_glide() {
        let x = vec![1.0; 4096];
        let (l, _, _) = run(&mut utility(&[]), &x, &x, &[(1000, GAIN as u32, 0.0)]);
        let jumps = l
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(jumps < 0.01, "{jumps}");
        assert!(l[4000] < 0.05);
    }

    #[test]
    fn sleeps_on_silence() {
        let silence = vec![0.0; 1024];
        let (_, _, s) = run(&mut utility(&[]), &silence, &silence, &[]);
        assert_eq!(s, ProcessStatus::Sleep);
    }

    #[test]
    fn survives_random_settings_without_allocating() {
        survives_random_settings(|| Box::new(Utility::new()), PARAMS);
    }
}
