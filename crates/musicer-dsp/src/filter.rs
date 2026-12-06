//! Filters for synth voices (spec §7.9.1): a topology-preserving state
//! variable filter and a zero-delay-feedback ladder. Coefficients are
//! computed once per control block; `process` runs per sample.

use crate::soft_clip;
use std::f32::consts::PI;

/// Prewarped integrator gain for `cutoff` Hz, kept below Nyquist.
#[inline]
pub fn prewarp(cutoff: f32, sample_rate: f32) -> f32 {
    (PI * cutoff.clamp(1.0, 0.49 * sample_rate) / sample_rate).tan()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SvfCoefs {
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl SvfCoefs {
    /// `resonance` 0..1; near 1 the filter rings for a long time.
    pub fn new(cutoff: f32, resonance: f32, sample_rate: f32) -> Self {
        let g = prewarp(cutoff, sample_rate);
        Self::with_k(g, 2.0 - 1.98 * resonance.clamp(0.0, 1.0))
    }

    /// Damping from a quality factor (bandwidth), for formant bands.
    pub fn with_q(cutoff: f32, q: f32, sample_rate: f32) -> Self {
        Self::with_k(prewarp(cutoff, sample_rate), 1.0 / q.max(0.1))
    }

    /// The damping factor `1/Q`; scaling the band output by it gives a
    /// band-pass with unity gain at the center.
    pub fn damping(&self) -> f32 {
        self.k
    }

    fn with_k(g: f32, k: f32) -> Self {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        Self { k, a1, a2, a3 }
    }
}

/// Simultaneous outputs of one state-variable filter step.
#[derive(Clone, Copy, Debug)]
pub struct SvfOut {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl SvfOut {
    pub fn notch(&self) -> f32 {
        self.low + self.high
    }

    pub fn peak(&self) -> f32 {
        self.low - self.high
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    #[inline]
    pub fn process(&mut self, c: &SvfCoefs, x: f32) -> SvfOut {
        let v3 = x - self.ic2;
        let v1 = c.a1 * self.ic1 + c.a2 * v3;
        let v2 = self.ic2 + c.a2 * self.ic1 + c.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        SvfOut {
            low: v2,
            band: v1,
            high: x - c.k * v1 - v2,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LadderCoefs {
    big_g: f32,
    k: f32,
    drive: f32,
    makeup: f32,
}

impl LadderCoefs {
    /// `resonance` 0..1 (self-oscillation near 1); `drive` is a linear gain
    /// into the saturating input stage.
    pub fn new(cutoff: f32, resonance: f32, drive: f32, sample_rate: f32) -> Self {
        let g = prewarp(cutoff, sample_rate);
        let k = 4.2 * resonance.clamp(0.0, 1.0);
        Self {
            big_g: g / (1.0 + g),
            k,
            drive: drive.max(0.0),
            // Partly restores the passband level that resonance takes away.
            makeup: 1.0 + 0.5 * k,
        }
    }
}

/// Four one-pole stages in a feedback loop (a Moog-style ladder). Returns
/// the 2-pole (12 dB/oct) and 4-pole (24 dB/oct) taps.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ladder {
    s: [f32; 4],
}

impl Ladder {
    #[inline]
    pub fn process(&mut self, c: &LadderCoefs, x: f32) -> (f32, f32) {
        let g = c.big_g;
        let b = 1.0 - g;
        // Each stage is y = g·in + b·s; the loop is solved without delay.
        let sigma =
            g * g * g * b * self.s[0] + g * g * b * self.s[1] + g * b * self.s[2] + b * self.s[3];
        let input = if c.drive > 1.0 {
            soft_clip(x * c.drive)
        } else {
            x * c.drive
        } * c.makeup;
        let g4 = g * g * g * g;
        let u = soft_clip((input - c.k * sigma) / (1.0 + c.k * g4));
        let mut y = u;
        let mut taps = [0.0; 4];
        for (i, s) in self.s.iter_mut().enumerate() {
            let v = (y - *s) * g;
            y = v + *s;
            *s = y + v;
            taps[i] = y;
        }
        (taps[1], taps[3])
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// Steady-state gain of `f` for a sine at `hz`.
    fn gain(hz: f32, mut f: impl FnMut(f32) -> f32) -> f32 {
        let n = 48_000;
        let mut peak = 0.0f32;
        for i in 0..n {
            let x = (i as f32 * hz / SR * std::f32::consts::TAU).sin() * 0.1;
            let y = f(x);
            if i > n / 2 {
                peak = peak.max(y.abs());
            }
        }
        peak / 0.1
    }

    #[test]
    fn svf_responses() {
        let c = SvfCoefs::new(1000.0, 0.0, SR);
        let lp = |hz| {
            let mut s = Svf::default();
            gain(hz, |x| s.process(&c, x).low)
        };
        let hp = |hz| {
            let mut s = Svf::default();
            gain(hz, |x| s.process(&c, x).high)
        };
        assert!((lp(100.0) - 1.0).abs() < 0.02);
        assert!(lp(10_000.0) < 0.02, "12 dB/oct above cutoff");
        assert!(hp(100.0) < 0.02);
        assert!((hp(10_000.0) - 1.0).abs() < 0.02);
        let resonant = SvfCoefs::new(1000.0, 0.9, SR);
        let mut s = Svf::default();
        assert!(gain(1000.0, |x| s.process(&resonant, x).low) > 4.0);
    }

    #[test]
    fn ladder_slopes() {
        let c = LadderCoefs::new(500.0, 0.0, 1.0, SR);
        let mut l = Ladder::default();
        let pass = gain(50.0, |x| l.process(&c, x).1);
        let mut l = Ladder::default();
        let stop24 = gain(5_000.0, |x| l.process(&c, x).1);
        let mut l = Ladder::default();
        let stop12 = gain(5_000.0, |x| l.process(&c, x).0);
        assert!((pass - 1.0).abs() < 0.05, "{pass}");
        assert!(stop24 < 2e-4 * 5.0, "~-80 dB a decade up: {stop24}");
        assert!(stop12 < 0.02 && stop12 > stop24 * 5.0, "{stop12}");
    }

    #[test]
    fn ladder_self_oscillates_but_stays_bounded() {
        let c = LadderCoefs::new(440.0, 1.0, 1.0, SR);
        let mut l = Ladder::default();
        l.process(&c, 0.5);
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let y = l.process(&c, 0.0).1;
            if i > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        assert!(peak > 0.05 && peak < 2.0, "{peak}");
    }
}
