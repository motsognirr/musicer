//! Engine-internal nodes: channel strips and the metronome.
//!
//! Unlike devices, these take plain values: dB, pan -1..1, mute 0/1.

use musicer_dsp::{LinearSmoother, SinePhase, db_to_gain, pan_gains};
use musicer_engine_api::{
    EventKind, MeterSlot, ProcessConfig, ProcessContext, ProcessStatus, Processor,
};
use std::sync::Arc;

/// Channel strip: volume, pan, mute and a peak meter.
pub struct TrackMixer {
    gain: LinearSmoother,
    left: LinearSmoother,
    right: LinearSmoother,
    mute: LinearSmoother,
    volume_db: f32,
    pan: f32,
    muted: bool,
    meter: Arc<MeterSlot>,
    ramp: u32,
}

impl TrackMixer {
    pub const VOLUME_DB: u32 = 0;
    pub const PAN: u32 = 1;
    pub const MUTE: u32 = 2;

    pub fn new(meter: Arc<MeterSlot>, volume_db: f32, pan: f32, muted: bool) -> Self {
        let (l, r) = pan_gains(pan);
        Self {
            gain: LinearSmoother::new(db_to_gain(volume_db)),
            left: LinearSmoother::new(l),
            right: LinearSmoother::new(r),
            mute: LinearSmoother::new(if muted { 0.0 } else { 1.0 }),
            volume_db,
            pan,
            muted,
            meter,
            ramp: 480,
        }
    }

    fn apply(&mut self, index: u32, value: f32) {
        match index {
            Self::VOLUME_DB => {
                self.volume_db = value;
                self.gain.set_target(db_to_gain(value), self.ramp);
            }
            Self::PAN => {
                self.pan = value;
                let (l, r) = pan_gains(value);
                self.left.set_target(l, self.ramp);
                self.right.set_target(r, self.ramp);
            }
            Self::MUTE => {
                self.muted = value >= 0.5;
                self.mute
                    .set_target(if self.muted { 0.0 } else { 1.0 }, self.ramp);
            }
            _ => {}
        }
    }

    fn settled(&self) -> bool {
        self.gain.is_settled()
            && self.left.is_settled()
            && self.right.is_settled()
            && self.mute.is_settled()
    }
}

impl Processor for TrackMixer {
    fn activate(&mut self, config: &ProcessConfig) {
        // 10 ms ramps.
        self.ramp = (config.sample_rate * 0.01) as u32;
    }

    fn set_param(&mut self, index: u32, value: f32) {
        self.apply(index, value);
        self.gain.reset(self.gain.target());
        self.left.reset(self.left.target());
        self.right.reset(self.right.target());
        self.mute.reset(self.mute.target());
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        let frames = ctx.frames;
        for e in ctx.events {
            if let EventKind::Param { index, value } = e.kind {
                self.apply(index, value);
            }
        }
        let in_l = &ctx.input.channel(0)[..frames];
        let in_r = &ctx.input.channel(1)[..frames];
        let (out_l, out_r) = ctx.output.stereo_mut();
        let (mut peak_l, mut peak_r) = (0.0f32, 0.0f32);
        for i in 0..frames {
            let g = self.gain.next() * self.mute.next();
            let l = in_l[i] * g * self.left.next();
            let r = in_r[i] * g * self.right.next();
            out_l[i] = l;
            out_r[i] = r;
            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
        }
        self.meter.store_max(peak_l, peak_r);
        if peak_l == 0.0 && peak_r == 0.0 && self.settled() {
            ProcessStatus::Sleep
        } else {
            ProcessStatus::Continue
        }
    }
}

/// Metronome click. A note-on with velocity 1.0 is an accented downbeat.
pub struct Metronome {
    osc: SinePhase,
    env: f32,
    decay: f32,
    sample_rate: f64,
    level: f32,
}

impl Default for Metronome {
    fn default() -> Self {
        Self::new()
    }
}

impl Metronome {
    pub fn new() -> Self {
        Self {
            osc: SinePhase::default(),
            env: 0.0,
            decay: 0.999,
            sample_rate: 48_000.0,
            level: 0.25,
        }
    }

    fn render(&mut self, l: &mut [f32], r: &mut [f32]) {
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            let s = if self.env > 1e-4 {
                let v = self.osc.next_radians().sin() as f32 * self.env * self.level;
                self.env *= self.decay;
                v
            } else {
                self.env = 0.0;
                0.0
            };
            *a = s;
            *b = s;
        }
    }
}

impl Processor for Metronome {
    fn activate(&mut self, config: &ProcessConfig) {
        self.sample_rate = config.sample_rate;
        // -60 dB in 40 ms.
        self.decay = (0.001f64.ln() / (0.04 * config.sample_rate)).exp() as f32;
    }

    fn set_param(&mut self, _index: u32, _value: f32) {}

    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        let frames = ctx.frames;
        let (l, r) = ctx.output.stereo_mut();
        let mut pos = 0;
        for e in ctx.events {
            if let EventKind::NoteOn { velocity, .. } = e.kind {
                let at = (e.offset as usize).min(frames);
                self.render(&mut l[pos..at], &mut r[pos..at]);
                pos = at;
                let hz = if velocity >= 1.0 { 1760.0 } else { 1320.0 };
                self.osc.reset();
                self.osc.set_frequency(hz, self.sample_rate);
                self.env = velocity;
            }
        }
        self.render(&mut l[pos..frames], &mut r[pos..frames]);
        if self.env == 0.0 {
            ProcessStatus::Sleep
        } else {
            ProcessStatus::Continue
        }
    }
}
