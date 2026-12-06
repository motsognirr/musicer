/// ADSR times in seconds and sustain level 0..=1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsrParams {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Release,
}

/// Linear attack; exponential decay and release that reach -60 dB of their
/// distance in the given time. Retriggering starts the attack from the
/// current level, so stolen or repeated voices don't click.
#[derive(Clone, Copy, Debug)]
pub struct Adsr {
    stage: Stage,
    level: f32,
    attack_step: f32,
    decay_coef: f32,
    sustain: f32,
    release_coef: f32,
}

/// Below this level a releasing envelope is finished (-80 dB).
const IDLE_LEVEL: f32 = 1e-4;

fn coef(seconds: f32, sample_rate: f32) -> f32 {
    let samples = (seconds * sample_rate).max(1.0);
    (0.001f32.ln() / samples).exp()
}

impl Adsr {
    pub fn new(params: AdsrParams, sample_rate: f32) -> Self {
        let mut e = Self {
            stage: Stage::Idle,
            level: 0.0,
            attack_step: 1.0,
            decay_coef: 0.0,
            sustain: 1.0,
            release_coef: 0.0,
        };
        e.set_params(params, sample_rate);
        e
    }

    pub fn set_params(&mut self, p: AdsrParams, sample_rate: f32) {
        self.attack_step = 1.0 / (p.attack * sample_rate).max(1.0);
        self.decay_coef = coef(p.decay, sample_rate);
        self.sustain = p.sustain.clamp(0.0, 1.0);
        self.release_coef = coef(p.release, sample_rate);
    }

    pub fn gate_on(&mut self) {
        self.stage = Stage::Attack;
    }

    pub fn gate_off(&mut self) {
        if self.stage != Stage::Idle {
            self.stage = Stage::Release;
        }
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

    #[inline]
    #[allow(clippy::should_implement_trait)] // per-sample DSP, not an iterator
    pub fn next(&mut self) -> f32 {
        match self.stage {
            Stage::Idle => {}
            Stage::Attack => {
                self.level += self.attack_step;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.level = self.sustain + (self.level - self.sustain) * self.decay_coef;
            }
            Stage::Release => {
                self.level *= self.release_coef;
                if self.level < IDLE_LEVEL {
                    self.level = 0.0;
                    self.stage = Stage::Idle;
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

    #[test]
    fn full_cycle() {
        let p = AdsrParams {
            attack: 0.01,
            decay: 0.1,
            sustain: 0.5,
            release: 0.1,
        };
        let mut e = Adsr::new(p, SR);
        assert!(e.is_idle());
        e.gate_on();
        let attack: Vec<f32> = (0..480).map(|_| e.next()).collect();
        assert!((attack[479] - 1.0).abs() < 1e-3, "peak after attack time");
        for _ in 0..48_000 {
            e.next();
        }
        assert!((e.level() - 0.5).abs() < 1e-3, "settles at sustain");
        e.gate_off();
        for _ in 0..4800 {
            e.next();
        }
        assert!(
            e.level() < 0.5 * 0.0011,
            "release reaches -60 dB in its time"
        );
        for _ in 0..4800 {
            e.next();
        }
        assert!(e.is_idle());
    }

    #[test]
    fn retrigger_starts_from_current_level() {
        let p = AdsrParams {
            attack: 0.01,
            decay: 0.1,
            sustain: 0.5,
            release: 1.0,
        };
        let mut e = Adsr::new(p, SR);
        e.gate_on();
        for _ in 0..1000 {
            e.next();
        }
        e.gate_off();
        e.next();
        let before = e.level();
        e.gate_on();
        let after = e.next();
        assert!(after > before && after - before < 0.01);
    }
}
