//! Band-limited classic waveforms with PolyBLEP / PolyBLAMP correction
//! (spec §7.9.1). A waveform is a pure function of its phase, so callers own
//! the phase accumulators (one per unison voice).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Sine,
    Triangle,
    Saw,
    Pulse,
}

/// Correction after a unit-height upward step, `x` = time since the step in
/// samples (`0..1`). Subtract `step * blep_after(x)` from a naive signal.
#[inline]
pub fn blep_after(x: f32) -> f32 {
    let y = 1.0 - x;
    0.5 * y * y
}

/// Two-sample PolyBLEP residual for a downward step of height 2 at phase 0
/// (a saw's wrap); `t` is the phase, `dt` the phase increment.
#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// PolyBLAMP residual for a corner at phase 0.
#[inline]
fn poly_blamp(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt - 1.0;
        -x * x * x / 3.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt + 1.0;
        x * x * x / 3.0
    } else {
        0.0
    }
}

#[inline]
fn wrap(t: f32) -> f32 {
    t - t.floor()
}

/// The uncorrected waveform at phase `t` (`0..1`), range `-1..=1`.
#[inline]
pub fn naive(wave: Wave, t: f32, pw: f32) -> f32 {
    match wave {
        Wave::Sine => (t * std::f32::consts::TAU).sin(),
        Wave::Triangle => 1.0 - 4.0 * (t - 0.5).abs(),
        Wave::Saw => 2.0 * t - 1.0,
        Wave::Pulse => {
            if t < pw {
                1.0
            } else {
                -1.0
            }
        }
    }
}

/// One band-limited sample at phase `t` (`0..1`) advancing by `dt` per
/// sample. `pw` is the pulse width (`0..1`) for [`Wave::Pulse`].
#[inline]
pub fn sample(wave: Wave, t: f32, dt: f32, pw: f32) -> f32 {
    let dt = dt.clamp(1e-7, 0.5);
    match wave {
        Wave::Sine => naive(wave, t, pw),
        Wave::Triangle => {
            // Corners at 0 (slope -4 → +4) and 0.5 (+4 → -4) per cycle.
            naive(wave, t, pw) + 4.0 * dt * (poly_blamp(t, dt) - poly_blamp(wrap(t + 0.5), dt))
        }
        Wave::Saw => naive(wave, t, pw) - poly_blep(t, dt),
        Wave::Pulse => {
            let pw = pw.clamp(dt, 1.0 - dt);
            naive(wave, t, pw) + poly_blep(t, dt) - poly_blep(wrap(t + 1.0 - pw), dt)
        }
    }
}

/// The step at phase 0 that [`sample`] already smooths: hard sync must
/// correct only the difference between this and the actual jump.
pub fn natural_step(wave: Wave) -> f32 {
    match wave {
        Wave::Saw => -2.0,
        Wave::Pulse => 2.0,
        Wave::Sine | Wave::Triangle => 0.0,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// In-place radix-2 FFT; returns magnitudes of the first half.
    pub(crate) fn spectrum(signal: &[f32]) -> Vec<f64> {
        let n = signal.len();
        assert!(n.is_power_of_two());
        let mut re: Vec<f64> = signal.iter().map(|&s| s as f64).collect();
        let mut im = vec![0.0f64; n];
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
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let ang = -std::f64::consts::TAU / len as f64;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (s, c) = (ang * k as f64).sin_cos();
                    let a = start + k;
                    let b = a + len / 2;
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
        (0..n / 2)
            .map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt())
            .collect()
    }

    /// Energy outside the harmonics of `bin`, relative to the total, in dB.
    fn alias_db(render: impl Fn(f32, f32) -> f32) -> f64 {
        const N: usize = 32_768;
        const BIN: usize = 1_200; // 1757.8 Hz at 48 kHz, exactly on a bin
        let dt = BIN as f32 / N as f32;
        let signal: Vec<f32> = (0..N)
            .map(|i| render(((i * BIN) % N) as f32 / N as f32, dt))
            .collect();
        let mag = spectrum(&signal);
        let (mut harm, mut other) = (0.0, 0.0);
        for (k, m) in mag.iter().enumerate().skip(1) {
            if k % BIN == 0 {
                harm += m * m;
            } else {
                other += m * m;
            }
        }
        10.0 * (other / harm).log10()
    }

    #[test]
    fn corrected_waves_alias_far_less_than_naive_ones() {
        for wave in [Wave::Saw, Wave::Pulse, Wave::Triangle] {
            let naive_db = alias_db(|t, _| naive(wave, t, 0.3));
            let blep_db = alias_db(|t, dt| sample(wave, t, dt, 0.3));
            assert!(
                blep_db < naive_db - 9.0,
                "{wave:?}: naive {naive_db:.1} dB, blep {blep_db:.1} dB"
            );
        }
    }

    #[test]
    fn waves_stay_in_range_and_have_no_dc() {
        for wave in [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Pulse] {
            let dt = 440.0 / 48_000.0;
            let mut t = 0.0f32;
            let mut sum = 0.0f64;
            let n = 48_000;
            for _ in 0..n {
                let s = sample(wave, t, dt, 0.5);
                assert!(s.abs() <= 1.1, "{wave:?} {s}");
                sum += s as f64;
                t = wrap(t + dt);
            }
            assert!(
                (sum / n as f64).abs() < 0.01,
                "{wave:?} DC {}",
                sum / n as f64
            );
        }
    }
}
