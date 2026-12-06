//! "EQ" (spec §7.10): eight bands of bell, shelf, cut (12–48 dB/oct),
//! notch, band-pass and tilt filters, each on both channels, mid, side,
//! left or right.
//!
//! Every band is a trapezoidal state-variable filter whose outputs are mixed
//! into the wanted shape (Simper's formulation), so frequency, gain and Q
//! can move while audio plays without clicks or instability.

use crate::fx::{self, CHUNK, Effect, Params, ramp};
use musicer_dsp::db_to_gain;
use musicer_engine_api::{
    DeviceDescriptor, DeviceRole, ParamDesc, ParamGroup, ParamMapping as M, ProcessConfig,
    ProcessContext, ProcessStatus, Processor,
};
use std::f32::consts::PI;

pub const TYPE_ID: &str = "musicer.eq";
pub const BANDS: usize = 8;

const OFF_ON: &[&str] = &["Off", "On"];
pub const BAND_TYPES: &[&str] = &[
    "Bell",
    "Low shelf",
    "High shelf",
    "Low cut",
    "High cut",
    "Notch",
    "Band pass",
    "Tilt",
];
pub const SLOPES: &[&str] = &["12 dB", "24 dB", "48 dB"];
pub const CHANNELS: &[&str] = &["Stereo", "Mid", "Side", "Left", "Right"];

const BELL: usize = 0;
const LOW_SHELF: usize = 1;
const HIGH_SHELF: usize = 2;
const LOW_CUT: usize = 3;
const HIGH_CUT: usize = 4;
const NOTCH: usize = 5;
const BAND_PASS: usize = 6;
const TILT: usize = 7;

/// Parameters per band, in this order.
const PER_BAND: usize = 7;
const ON: usize = 0;
const TYPE: usize = 1;
const SLOPE: usize = 2;
const CHAN: usize = 3;
pub const FREQ: usize = 4;
pub const GAIN: usize = 5;
const Q: usize = 6;

macro_rules! eq_params {
    ($(($n:literal, $on:expr, $ty:expr, $freq:expr, $q:expr)),* $(,)?) => {
        &[
            $(
                ParamDesc {
                    key: concat!("b", $n, ".on"),
                    name: "On",
                    default: $on,
                    mapping: M::Choice(OFF_ON),
                    unit: "",
                },
                ParamDesc {
                    key: concat!("b", $n, ".type"),
                    name: "Type",
                    default: $ty as f32,
                    mapping: M::Choice(BAND_TYPES),
                    unit: "",
                },
                ParamDesc {
                    key: concat!("b", $n, ".slope"),
                    name: "Slope",
                    default: 1.0,
                    mapping: M::Choice(SLOPES),
                    unit: "",
                },
                ParamDesc {
                    key: concat!("b", $n, ".chan"),
                    name: "Channel",
                    default: 0.0,
                    mapping: M::Choice(CHANNELS),
                    unit: "",
                },
                ParamDesc {
                    key: concat!("b", $n, ".freq"),
                    name: "Freq",
                    default: $freq,
                    mapping: M::Exponential {
                        min: 20.0,
                        max: 20_000.0,
                    },
                    unit: "Hz",
                },
                ParamDesc {
                    key: concat!("b", $n, ".gain"),
                    name: "Gain",
                    default: 0.0,
                    mapping: M::Linear {
                        min: -24.0,
                        max: 24.0,
                    },
                    unit: "dB",
                },
                ParamDesc {
                    key: concat!("b", $n, ".q"),
                    name: "Q",
                    default: $q,
                    mapping: M::Exponential { min: 0.1, max: 18.0 },
                    unit: "",
                },
            )*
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
        ]
    };
}

pub static PARAMS: &[ParamDesc] = eq_params![
    (1, 0.0, LOW_CUT, 30.0, 0.71),
    (2, 1.0, LOW_SHELF, 100.0, 0.71),
    (3, 1.0, BELL, 250.0, 1.0),
    (4, 1.0, BELL, 1000.0, 1.0),
    (5, 1.0, BELL, 2500.0, 1.0),
    (6, 1.0, BELL, 6000.0, 1.0),
    (7, 1.0, HIGH_SHELF, 10_000.0, 0.71),
    (8, 0.0, HIGH_CUT, 18_000.0, 0.71),
];

const N: usize = PARAMS.len();
const OUT: usize = BANDS * PER_BAND;

macro_rules! band_group {
    ($n:literal) => {
        ParamGroup {
            name: concat!("Band ", $n),
            prefixes: &[concat!("b", $n, ".")],
            columns: 4,
        }
    };
}

pub static DESCRIPTOR: DeviceDescriptor = DeviceDescriptor {
    type_id: TYPE_ID,
    name: "EQ",
    version: 1,
    role: DeviceRole::Effect,
    params: PARAMS,
    groups: &[
        band_group!(1),
        band_group!(2),
        band_group!(3),
        band_group!(4),
        band_group!(5),
        band_group!(6),
        band_group!(7),
        band_group!(8),
        ParamGroup {
            name: "Output",
            prefixes: &["out."],
            columns: 0,
        },
    ],
};

/// The parameter index of a band's setting (`band` from 0).
pub const fn band_param(band: usize, which: usize) -> usize {
    band * PER_BAND + which
}

/// Butterworth stage Qs for 24 and 48 dB/oct cuts.
const Q24: [f32; 2] = [0.541_196_1, 1.306_563];
const Q48: [f32; 4] = [0.509_795_6, 0.601_344_9, 0.899_976_2, 2.562_915_4];
const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// One filter stage: SVF coefficients and the output mix.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stage {
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    m0: f32,
    m1: f32,
    m2: f32,
}

impl Stage {
    fn new(g: f32, k: f32, m: [f32; 3]) -> Self {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self {
            g,
            k,
            a1,
            a2,
            a3: g * a2,
            m0: m[0],
            m1: m[1],
            m2: m[2],
        }
    }

    #[inline]
    fn process(&self, s: &mut [f32; 2], x: f32) -> f32 {
        let v3 = x - s[1];
        let v1 = self.a1 * s[0] + self.a2 * v3;
        let v2 = s[1] + self.a2 * s[0] + self.a3 * v3;
        s[0] = 2.0 * v1 - s[0];
        s[1] = 2.0 * v2 - s[1];
        self.m0 * x + self.m1 * v1 + self.m2 * v2
    }

    /// Magnitude of the stage's response at `w` radians per sample.
    fn magnitude(&self, w: f32) -> f32 {
        let z1 = C::new(w.cos(), -w.sin());
        let z2 = z1.mul(z1);
        let one = C::new(1.0, 0.0);
        let hp = one.sub(z1.scale(2.0)).add(z2); // (1 - z⁻¹)²
        let lp = one.add(z1.scale(2.0)).add(z2); // (1 + z⁻¹)²
        let bp = one.sub(z2); // (1 - z⁻²)
        let (g, k) = (self.g, self.k);
        let den = hp.add(bp.scale(g * k)).add(lp.scale(g * g));
        let num = den
            .scale(self.m0)
            .add(bp.scale(self.m1 * g))
            .add(lp.scale(self.m2 * g * g));
        (num.abs2() / den.abs2().max(1e-30)).sqrt()
    }
}

/// Just enough complex arithmetic for frequency responses.
#[derive(Clone, Copy)]
struct C {
    re: f32,
    im: f32,
}

impl C {
    fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }
    fn add(self, o: C) -> C {
        C::new(self.re + o.re, self.im + o.im)
    }
    fn sub(self, o: C) -> C {
        C::new(self.re - o.re, self.im - o.im)
    }
    fn mul(self, o: C) -> C {
        C::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
    fn scale(self, s: f32) -> C {
        C::new(self.re * s, self.im * s)
    }
    fn abs2(self) -> f32 {
        self.re * self.re + self.im * self.im
    }
}

/// A band's filter: up to four stages in series.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BandFilter {
    stages: [Stage; 4],
    count: usize,
}

/// Plain settings of one band.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BandSettings {
    on: bool,
    kind: usize,
    slope: usize,
    chan: usize,
    freq: f32,
    gain_db: f32,
    q: f32,
}

impl BandSettings {
    fn read(value: impl Fn(usize) -> f32, band: usize) -> Self {
        let v = |w| value(band_param(band, w));
        Self {
            on: v(ON) >= 0.5,
            kind: v(TYPE) as usize,
            slope: v(SLOPE) as usize,
            chan: v(CHAN) as usize,
            freq: v(FREQ),
            gain_db: v(GAIN),
            q: v(Q),
        }
    }

    /// The settings that change the filter's structure; a change resets it.
    fn shape(&self) -> (bool, usize, usize, usize) {
        (self.on, self.kind, self.slope, self.chan)
    }

    fn filter(&self, sample_rate: f32) -> BandFilter {
        let freq = self.freq.clamp(10.0, 0.49 * sample_rate);
        let t = (PI * freq / sample_rate).tan();
        let q = self.q.max(0.05);
        let k = 1.0 / q;
        let a = 10f32.powf(self.gain_db / 40.0);
        let mut f = BandFilter::default();
        let mut one = |s: Stage| {
            f.stages[0] = s;
            f.count = 1;
        };
        match self.kind {
            BELL => {
                let k = 1.0 / (q * a);
                one(Stage::new(t, k, [1.0, k * (a * a - 1.0), 0.0]));
            }
            LOW_SHELF => {
                one(Stage::new(
                    t / a.sqrt(),
                    k,
                    [1.0, k * (a - 1.0), a * a - 1.0],
                ));
            }
            HIGH_SHELF => {
                one(Stage::new(
                    t * a.sqrt(),
                    k,
                    [a * a, k * (1.0 - a) * a, 1.0 - a * a],
                ));
            }
            TILT => {
                // A high shelf, scaled so the lows fall as much as the
                // highs rise.
                one(Stage::new(
                    t * a.sqrt(),
                    k,
                    [a, k * (1.0 - a), (1.0 - a * a) / a],
                ));
            }
            NOTCH => one(Stage::new(t, k, [1.0, -k, 0.0])),
            BAND_PASS => one(Stage::new(t, k, [0.0, k, 0.0])),
            LOW_CUT | HIGH_CUT => {
                let qs: &[f32] = match self.slope {
                    0 => &[BUTTERWORTH_Q],
                    1 => &Q24,
                    _ => &Q48,
                };
                // Q sharpens the last stage: the default (0.71) is a plain
                // Butterworth response.
                let resonance = q / BUTTERWORTH_Q;
                for (i, &sq) in qs.iter().enumerate() {
                    let sq = if i + 1 == qs.len() {
                        sq * resonance
                    } else {
                        sq
                    };
                    let k = 1.0 / sq;
                    f.stages[i] = if self.kind == LOW_CUT {
                        Stage::new(t, k, [1.0, -k, -1.0])
                    } else {
                        Stage::new(t, k, [0.0, 0.0, 1.0])
                    };
                }
                f.count = qs.len();
            }
            _ => {}
        }
        f
    }
}

/// The EQ's frequency response for a set of normalized parameter values,
/// for drawing. Band channel modes are ignored: the curve shows every band.
pub struct EqCurve {
    bands: Vec<BandFilter>,
    output_db: f32,
    sample_rate: f32,
}

impl EqCurve {
    pub fn new(normalized: &[f32], sample_rate: f32) -> Self {
        let value = |i: usize| PARAMS[i].mapping.to_plain(normalized[i]);
        let bands = (0..BANDS)
            .map(|b| BandSettings::read(value, b))
            .filter(|s| s.on)
            .map(|s| s.filter(sample_rate))
            .collect();
        Self {
            bands,
            output_db: value(OUT),
            sample_rate,
        }
    }

    /// Gain in dB at `hz`.
    pub fn db_at(&self, hz: f32) -> f32 {
        let w = 2.0 * PI * hz.min(0.499 * self.sample_rate) / self.sample_rate;
        let mut m = 1.0f32;
        for b in &self.bands {
            for s in &b.stages[..b.count] {
                m *= s.magnitude(w);
            }
        }
        20.0 * m.max(1e-6).log10() + self.output_db
    }

    /// Where a band's handle sits: its frequency and gain (`None` if off).
    pub fn handle(normalized: &[f32], band: usize) -> Option<(f32, f32)> {
        let value = |i: usize| PARAMS[i].mapping.to_plain(normalized[i]);
        let s = BandSettings::read(value, band);
        s.on.then_some((s.freq, s.gain_db))
    }
}

pub struct Eq {
    params: Params<N>,
    sample_rate: f32,
    filters: [BandFilter; BANDS],
    shapes: [(bool, usize, usize, usize); BANDS],
    channels: [usize; BANDS],
    /// Filter state per band, stage and channel.
    state: [[[[f32; 2]; 4]; 2]; BANDS],
    dirty: bool,
    out_gain: f32,
}

impl Default for Eq {
    fn default() -> Self {
        Self::new()
    }
}

impl Eq {
    pub fn new() -> Self {
        let mut eq = Self {
            params: Params::new(PARAMS),
            sample_rate: 48_000.0,
            filters: [BandFilter::default(); BANDS],
            shapes: [(false, 0, 0, 0); BANDS],
            channels: [0; BANDS],
            state: [[[[0.0; 2]; 4]; 2]; BANDS],
            dirty: true,
            out_gain: 1.0,
        };
        eq.update_filters();
        eq
    }

    fn update_filters(&mut self) {
        for b in 0..BANDS {
            let s = BandSettings::read(|i| self.params.get(i), b);
            if s.shape() != self.shapes[b] {
                self.shapes[b] = s.shape();
                self.state[b] = [[[0.0; 2]; 4]; 2];
            }
            self.channels[b] = s.chan;
            self.filters[b] = if s.on {
                s.filter(self.sample_rate)
            } else {
                BandFilter::default()
            };
        }
        self.dirty = false;
    }

    #[inline]
    fn run(filter: &BandFilter, state: &mut [[f32; 2]; 4], mut x: f32) -> f32 {
        for (s, st) in filter.stages[..filter.count].iter().zip(state.iter_mut()) {
            x = s.process(st, x);
        }
        x
    }
}

impl Effect for Eq {
    fn param(&mut self, index: u32, value: f32) {
        self.params.set(index, value);
        self.dirty = true;
    }

    fn chunk(&mut self, inp: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let n = inp[0].len();
        debug_assert!(n <= CHUNK);
        if self.params.glide(n) || self.dirty {
            self.update_filters();
        }
        let from = self.out_gain;
        let to = db_to_gain(self.params.get(OUT));
        let [out_l, out_r] = out;
        for i in 0..n {
            let (mut l, mut r) = (inp[0][i], inp[1][i]);
            for b in 0..BANDS {
                let f = &self.filters[b];
                if f.count == 0 {
                    continue;
                }
                let [sl, sr] = &mut self.state[b];
                match self.channels[b] {
                    0 => {
                        l = Self::run(f, sl, l);
                        r = Self::run(f, sr, r);
                    }
                    1 => {
                        let m = Self::run(f, sl, 0.5 * (l + r));
                        let s = 0.5 * (l - r);
                        (l, r) = (m + s, m - s);
                    }
                    2 => {
                        let m = 0.5 * (l + r);
                        let s = Self::run(f, sl, 0.5 * (l - r));
                        (l, r) = (m + s, m - s);
                    }
                    3 => l = Self::run(f, sl, l),
                    _ => r = Self::run(f, sr, r),
                }
            }
            let g = ramp(from, to, i, n);
            out_l[i] = l * g;
            out_r[i] = r * g;
        }
        self.out_gain = to;
    }

    fn busy(&self) -> bool {
        self.params.is_gliding()
    }
}

impl Processor for Eq {
    fn activate(&mut self, config: &ProcessConfig) {
        self.sample_rate = config.sample_rate as f32;
        self.params.activate(self.sample_rate);
        self.state = [[[[0.0; 2]; 4]; 2]; BANDS];
        self.update_filters();
        self.out_gain = db_to_gain(self.params.get(OUT));
    }

    fn set_param(&mut self, index: u32, value: f32) {
        self.params.set_now(index, value);
        self.update_filters();
        self.out_gain = db_to_gain(self.params.get(OUT));
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        fx::process(self, ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::testing::*;

    fn eq(settings: &[(usize, usize, f32)]) -> Eq {
        let mut e = Eq::new();
        for &(band, which, plain) in settings {
            let i = band_param(band, which);
            e.set_param(i as u32, PARAMS[i].mapping.to_normalized(plain));
        }
        e.activate(&config());
        e
    }

    /// Gain in dB of a sine at `hz` through `e`, after it settles.
    fn measure(e: &mut Eq, hz: f32) -> f32 {
        let x = sine(hz, 0.5, 0.25);
        let (l, _, _) = run(e, &x, &x, &[]);
        let tail = x.len() / 2;
        db(rms(&l[tail..]) / rms(&x[tail..]))
    }

    #[test]
    fn defaults_are_transparent() {
        let x = sine(440.0, 0.1, 0.5);
        let (l, r, _) = run(&mut eq(&[]), &x, &x, &[]);
        for i in 0..x.len() {
            assert!((l[i] - x[i]).abs() < 1e-5 && (r[i] - x[i]).abs() < 1e-5);
        }
    }

    #[test]
    fn bell_boosts_its_band_only() {
        let s = [(3, GAIN, 12.0), (3, FREQ, 1000.0)];
        assert!((measure(&mut eq(&s), 1000.0) - 12.0).abs() < 0.3);
        assert!(measure(&mut eq(&s), 60.0).abs() < 0.3);
        assert!(measure(&mut eq(&s), 15_000.0).abs() < 0.5);
    }

    #[test]
    fn cuts_have_their_slopes() {
        for (slope, min_drop) in [(0.0, 20.0), (1.0, 40.0), (2.0, 80.0)] {
            let s = [(0, ON, 1.0), (0, FREQ, 400.0), (0, SLOPE, slope)];
            let drop = -measure(&mut eq(&s), 100.0);
            assert!(drop > min_drop, "slope {slope}: {drop} dB");
            assert!(measure(&mut eq(&s), 4000.0).abs() < 0.3);
        }
        let s = [(7, ON, 1.0), (7, FREQ, 1000.0), (7, SLOPE, 1.0)];
        assert!(measure(&mut eq(&s), 4000.0) < -40.0);
    }

    #[test]
    fn shelves_and_tilt() {
        let low = [(1, GAIN, -9.0), (1, FREQ, 200.0)];
        assert!((measure(&mut eq(&low), 30.0) + 9.0).abs() < 0.3);
        assert!(measure(&mut eq(&low), 5000.0).abs() < 0.3);
        let high = [(6, GAIN, 6.0), (6, FREQ, 3000.0)];
        assert!((measure(&mut eq(&high), 16_000.0) - 6.0).abs() < 0.5);
        let tilt = [(5, TYPE, TILT as f32), (5, GAIN, 8.0), (5, FREQ, 1000.0)];
        assert!((measure(&mut eq(&tilt), 30.0) + 4.0).abs() < 0.3);
        assert!((measure(&mut eq(&tilt), 18_000.0) - 4.0).abs() < 0.5);
    }

    #[test]
    fn curve_matches_the_audio() {
        let mut rng = musicer_dsp::Rng::new(3);
        for _ in 0..6 {
            let mut e = Eq::new();
            for b in 0..BANDS {
                for (w, v) in [
                    (ON, 1.0),
                    (TYPE, (rng.unit() * 7.99).floor()),
                    (SLOPE, (rng.unit() * 2.99).floor()),
                    (FREQ, 100.0 * 100f32.powf(rng.unit())),
                    (GAIN, 24.0 * rng.bipolar()),
                    (Q, 0.3 + 3.0 * rng.unit()),
                ] {
                    let i = band_param(b, w);
                    e.set_param(i as u32, PARAMS[i].mapping.to_normalized(v));
                }
            }
            e.activate(&config());
            let curve = EqCurve::new(e.params.normalized(), SR as f32);
            for hz in [80.0, 700.0, 5000.0] {
                let want = curve.db_at(hz);
                if want < -60.0 {
                    continue;
                }
                let got = measure(&mut e, hz);
                assert!((got - want).abs() < 0.5, "{hz} Hz: {got} vs {want}");
            }
        }
    }

    #[test]
    fn side_bands_leave_mono_alone() {
        let s = [(3, CHAN, 2.0), (3, GAIN, 15.0), (3, FREQ, 1000.0)];
        let x = sine(1000.0, 0.2, 0.5);
        let (l, _, _) = run(&mut eq(&s), &x, &x, &[]);
        assert!((rms(&l) / rms(&x) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn sweeping_a_band_does_not_click() {
        let x = sine(500.0, 0.5, 0.5);
        let i = band_param(3, FREQ) as u32;
        let g = band_param(3, GAIN) as u32;
        let events: Vec<(u32, u32, f32)> = (0..40)
            .flat_map(|k| {
                let at = 512 + k * 512;
                [(at, i, (k % 7) as f32 / 7.0), (at, g, (k % 5) as f32 / 5.0)]
            })
            .collect();
        let (l, _, _) = run(&mut eq(&[]), &x, &x, &events);
        let jump = l
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(jump < 0.8, "{jump}");
        assert!(l.iter().all(|v| v.is_finite() && v.abs() < 8.0));
    }

    #[test]
    fn survives_random_settings_without_allocating() {
        survives_random_settings(|| Box::new(Eq::new()), PARAMS);
    }
}
