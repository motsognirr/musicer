//! Small helpers shared by devices.

/// Smooth saturation, close to `tanh` and exactly ±1 beyond ±3.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    if x <= -3.0 {
        -1.0
    } else if x >= 3.0 {
        1.0
    } else {
        let x2 = x * x;
        x * (27.0 + x2) / (27.0 + 9.0 * x2)
    }
}

/// Frequency of a (fractional) MIDI note, A4 = 69 = 440 Hz.
#[inline]
pub fn note_to_hz(note: f32) -> f32 {
    440.0 * ((note - 69.0) / 12.0).exp2()
}

/// Inverse of [`note_to_hz`].
#[inline]
pub fn hz_to_note(hz: f32) -> f32 {
    69.0 + 12.0 * (hz.max(1e-3) / 440.0).log2()
}

/// A tiny, fast, deterministic random generator (xorshift32) for noise,
/// drift and random modulation. Not for anything that needs real randomness.
#[derive(Clone, Copy, Debug)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Uniform in `0..1`.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform in `-1..1`.
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_clip_is_smooth_and_bounded() {
        assert_eq!(soft_clip(0.0), 0.0);
        assert!((soft_clip(0.1) - 0.1f32.tanh()).abs() < 1e-3);
        assert!((soft_clip(2.999) - 1.0).abs() < 1e-2);
        assert_eq!(soft_clip(10.0), 1.0);
        assert_eq!(soft_clip(-10.0), -1.0);
    }

    #[test]
    fn notes_and_random() {
        assert_eq!(note_to_hz(69.0), 440.0);
        assert!((hz_to_note(note_to_hz(37.3)) - 37.3).abs() < 1e-4);
        let mut r = Rng::new(1);
        let mean: f32 = (0..10_000).map(|_| r.bipolar()).sum::<f32>() / 10_000.0;
        assert!(mean.abs() < 0.03);
        assert!((0..1000).all(|_| (0.0..1.0).contains(&r.unit())));
    }
}
