//! A DAHDSR envelope with adjustable curves (spec §7.9.1), advanced at
//! control rate: callers step it once per block of a few samples and
//! interpolate in between.

/// Times in seconds, sustain 0..1, curves -1..1 (0 = linear, positive =
/// fast start then slow, like an analog RC envelope).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvParams {
    pub delay: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub attack_curve: f32,
    pub decay_curve: f32,
}

impl Default for EnvParams {
    fn default() -> Self {
        Self {
            delay: 0.0,
            attack: 0.005,
            hold: 0.0,
            decay: 0.3,
            sustain: 0.7,
            release: 0.3,
            attack_curve: 0.0,
            decay_curve: 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Idle,
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy, Debug)]
pub struct Envelope {
    stage: Stage,
    /// Progress through the current stage, 0..1.
    pos: f32,
    /// Level at the start of the current stage.
    from: f32,
    level: f32,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            stage: Stage::Idle,
            pos: 0.0,
            from: 0.0,
            level: 0.0,
        }
    }
}

/// Maps progress `p` (0..1) through a segment to 0..1 with curvature `c`.
#[inline]
pub fn curve(p: f32, c: f32) -> f32 {
    let k = c.clamp(-1.0, 1.0) * 6.0;
    if k.abs() < 1e-3 {
        p
    } else {
        (1.0 - (-k * p).exp()) / (1.0 - (-k).exp())
    }
}

impl Envelope {
    /// Starts (or restarts) from the current level, so retriggering a
    /// sounding voice never clicks.
    pub fn gate_on(&mut self) {
        self.stage = Stage::Delay;
        self.pos = 0.0;
        self.from = self.level;
    }

    pub fn gate_off(&mut self) {
        if !matches!(self.stage, Stage::Idle | Stage::Release) {
            self.stage = Stage::Release;
            self.pos = 0.0;
            self.from = self.level;
        }
    }

    /// Silences at once (for voices that are reset, not stolen).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    pub fn is_releasing(&self) -> bool {
        self.stage == Stage::Release
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    /// Advances by `samples` and returns the new level.
    pub fn advance(&mut self, p: &EnvParams, samples: f32, sample_rate: f32) -> f32 {
        let mut n = samples;
        while n > 0.0 {
            let (time, next) = match self.stage {
                Stage::Idle => break,
                Stage::Sustain => {
                    self.level = p.sustain;
                    break;
                }
                Stage::Delay => (p.delay, Stage::Attack),
                Stage::Attack => (p.attack, Stage::Hold),
                Stage::Hold => (p.hold, Stage::Decay),
                Stage::Decay => (p.decay, Stage::Sustain),
                Stage::Release => (p.release, Stage::Idle),
            };
            let len = time * sample_rate;
            let left = (1.0 - self.pos) * len;
            let done = len < 1.0 || n >= left;
            if done {
                n -= left.max(0.0);
                self.pos = 1.0;
            } else {
                self.pos += n / len;
                n = 0.0;
            }
            self.level = match self.stage {
                Stage::Delay => self.from,
                Stage::Attack => self.from + (1.0 - self.from) * curve(self.pos, p.attack_curve),
                Stage::Hold => 1.0,
                Stage::Decay => {
                    p.sustain + (1.0 - p.sustain) * (1.0 - curve(self.pos, p.decay_curve))
                }
                Stage::Release => self.from * (1.0 - curve(self.pos, p.decay_curve)),
                Stage::Idle | Stage::Sustain => self.level,
            };
            if done {
                self.stage = next;
                self.pos = 0.0;
                self.from = self.level;
                if next == Stage::Idle {
                    self.level = 0.0;
                }
            }
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn run(e: &mut Envelope, p: &EnvParams, seconds: f32) -> f32 {
        let blocks = (seconds * SR / 16.0).round() as usize;
        for _ in 0..blocks {
            e.advance(p, 16.0, SR);
        }
        e.level()
    }

    #[test]
    fn stages_take_their_times() {
        let p = EnvParams {
            delay: 0.1,
            attack: 0.1,
            hold: 0.1,
            decay: 0.1,
            sustain: 0.5,
            release: 0.1,
            attack_curve: 0.0,
            decay_curve: 0.0,
        };
        let mut e = Envelope::default();
        e.gate_on();
        assert_eq!(run(&mut e, &p, 0.09), 0.0, "delay");
        assert!((run(&mut e, &p, 0.06) - 0.5).abs() < 0.02, "half way up");
        assert!((run(&mut e, &p, 0.1) - 1.0).abs() < 1e-6, "holding");
        assert_eq!(e.stage(), Stage::Hold);
        assert!((run(&mut e, &p, 0.1) - 0.75).abs() < 0.02, "half way down");
        assert_eq!(run(&mut e, &p, 1.0), 0.5);
        e.gate_off();
        assert!((run(&mut e, &p, 0.05) - 0.25).abs() < 0.02);
        run(&mut e, &p, 0.06);
        assert!(e.is_idle());
        assert_eq!(e.level(), 0.0);
    }

    #[test]
    fn zero_times_jump_and_retrigger_is_continuous() {
        let p = EnvParams {
            delay: 0.0,
            attack: 0.0,
            hold: 0.0,
            decay: 0.0,
            sustain: 0.3,
            release: 0.2,
            ..EnvParams::default()
        };
        let mut e = Envelope::default();
        e.gate_on();
        assert_eq!(e.advance(&p, 16.0, SR), 0.3);
        e.gate_off();
        let mid = run(&mut e, &p, 0.1);
        e.gate_on();
        let slow = EnvParams { attack: 0.1, ..p };
        let next = e.advance(&slow, 16.0, SR);
        assert!(next >= mid && next - mid < 0.02, "{mid} -> {next}");
    }

    #[test]
    fn curves_bend_but_keep_endpoints() {
        for c in [-1.0, -0.3, 0.0, 0.5, 1.0] {
            assert!(curve(0.0, c).abs() < 1e-6);
            assert!((curve(1.0, c) - 1.0).abs() < 1e-5);
        }
        assert!(curve(0.25, 0.8) > 0.5, "positive: fast start");
        assert!(curve(0.25, -0.8) < 0.1, "negative: slow start");
    }
}
