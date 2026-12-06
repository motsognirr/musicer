/// Frequency of a MIDI key in equal temperament, A4 (69) = 440 Hz.
pub fn midi_to_hz(key: f32) -> f32 {
    440.0 * 2f32.powf((key - 69.0) / 12.0)
}

/// A phase accumulator in `0..1`, kept in `f64` so long notes stay in tune.
#[derive(Clone, Copy, Debug, Default)]
pub struct SinePhase {
    phase: f64,
    increment: f64,
}

impl SinePhase {
    pub fn set_frequency(&mut self, hz: f64, sample_rate: f64) {
        self.increment = hz / sample_rate;
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
    }

    /// Current phase in radians, then advances one sample.
    #[inline]
    pub fn next_radians(&mut self) -> f64 {
        let p = self.phase * std::f64::consts::TAU;
        self.phase += self.increment;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuning() {
        assert_eq!(midi_to_hz(69.0), 440.0);
        assert!((midi_to_hz(60.0) - 261.6256).abs() < 1e-3);
        assert!((midi_to_hz(81.0) - 880.0).abs() < 1e-3);
    }

    #[test]
    fn sine_frequency_is_correct() {
        let sr = 48_000.0;
        let mut osc = SinePhase::default();
        osc.set_frequency(1000.0, sr);
        let samples: Vec<f64> = (0..48_000).map(|_| osc.next_radians().sin()).collect();
        let rising = samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        assert!((999..=1001).contains(&rising), "{rising} cycles");
    }
}
