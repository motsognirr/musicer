//! "Analog": the subtractive synth (spec §7.9.1).
//!
//! Three oscillators with unison, sync, FM and ring modulation, a sub
//! oscillator and noise feed two filters (ladder, state-variable, comb,
//! formant) in serial, parallel or split routing. Three DAHDSR envelopes,
//! two LFOs and an eight-slot mod matrix shape each voice. Polyphony, mono
//! and legato modes with glide; per-note analog drift.

mod params;
mod patch;
mod voice;

#[cfg(test)]
mod tests;

pub use params::{DESCRIPTOR, PARAMS, TYPE_ID};

use musicer_dsp::{Rng, pan_gains, soft_clip};
use musicer_engine_api::{
    EventKind, ProcessConfig, ProcessContext, ProcessStatus, Processor, TransportInfo,
};
use params::*;
use patch::{GlideMode, Patch, Steal, VoiceMode};
use std::f32::consts::SQRT_2;
use voice::{CHUNK, Shared, Voice, advance_lfo, lfo_value};

pub const MAX_VOICES: usize = 32;

/// Held keys remembered in mono modes, for last-note priority.
const NOTE_STACK: usize = 16;

/// Time constant of parameter smoothing.
const SMOOTHING_SECONDS: f32 = 0.008;

/// Lowest comb filter frequency; sets the delay line length.
const COMB_MIN_HZ: f32 = 20.0;

#[derive(Clone, Copy, Default)]
struct Held {
    note_id: u32,
    key: u8,
    velocity: f32,
}

pub struct AnalogSynth {
    /// Normalized values as last set.
    target: [f32; PARAM_COUNT],
    /// Normalized values the sound currently uses, gliding to `target`.
    current: [f32; PARAM_COUNT],
    gliding: bool,
    patch: Patch,
    sample_rate: f32,

    voices: Vec<Voice>,
    age: u64,
    pedal: bool,
    held: [Held; NOTE_STACK],
    held_len: usize,
    last_pitch: Option<f32>,

    bend: f32,
    modwheel: f32,
    aftertouch: f32,

    free_phase: [f64; 2],
    free_rand: [[f32; 2]; 2],
    rng: Rng,
    bpm: f64,

    /// Output gains (level × pan) at the end of the last block.
    out_gains: (f32, f32),
}

impl Default for AnalogSynth {
    fn default() -> Self {
        Self::new()
    }
}

impl AnalogSynth {
    pub fn new() -> Self {
        let target: [f32; PARAM_COUNT] = std::array::from_fn(|i| PARAMS[i].normalized_default());
        let patch = Patch::from_params(&target);
        let mut s = Self {
            target,
            current: target,
            gliding: false,
            patch,
            sample_rate: 48_000.0,
            voices: Vec::new(),
            age: 0,
            pedal: false,
            held: [Held::default(); NOTE_STACK],
            held_len: 0,
            last_pitch: None,
            bend: 0.0,
            modwheel: 0.0,
            aftertouch: 0.0,
            free_phase: [0.0; 2],
            free_rand: [[0.0; 2]; 2],
            rng: Rng::new(0x5EED_CAFE),
            bpm: 120.0,
            out_gains: (0.0, 0.0),
        };
        s.allocate_voices();
        s.out_gains = s.target_out_gains();
        s
    }

    fn allocate_voices(&mut self) {
        let comb_len = (self.sample_rate / COMB_MIN_HZ) as usize + 4;
        self.voices = (0..MAX_VOICES)
            .map(|i| Voice::new(i as u32 + 1, comb_len))
            .collect();
    }

    fn target_out_gains(&self) -> (f32, f32) {
        let (l, r) = pan_gains(self.patch.out_pan);
        (
            l * SQRT_2 * self.patch.out_gain,
            r * SQRT_2 * self.patch.out_gain,
        )
    }

    /// Number of sounding voices (for tests and meters).
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    fn apply_param(&mut self, index: u32, value: f32) {
        let i = index as usize;
        if i >= PARAM_COUNT {
            return;
        }
        let value = value.clamp(0.0, 1.0);
        self.target[i] = value;
        if PARAMS[i].mapping.is_discrete() {
            self.current[i] = value;
            let old = self.patch;
            self.patch = Patch::from_params(&self.current);
            self.after_structural_change(&old);
        } else {
            self.gliding = true;
        }
    }

    /// Keeps voices consistent with a new voice count or mode.
    fn after_structural_change(&mut self, old: &Patch) {
        let p = &self.patch;
        if p.voice_count < old.voice_count {
            for v in self.voices.iter_mut().skip(p.voice_count) {
                if v.active {
                    v.release();
                }
            }
        }
        if p.voice_mode != old.voice_mode {
            self.held_len = 0;
            for v in &mut self.voices {
                if v.active {
                    v.release();
                }
            }
        }
    }

    /// Moves `current` toward `target` by one block of `n` samples.
    fn glide_params(&mut self, n: usize) {
        if !self.gliding {
            return;
        }
        let k = 1.0 - (-(n as f32) / (SMOOTHING_SECONDS * self.sample_rate)).exp();
        let mut still = false;
        for (c, t) in self.current.iter_mut().zip(&self.target) {
            let diff = t - *c;
            if diff.abs() < 1e-5 {
                *c = *t;
            } else {
                *c += diff * k;
                still = true;
            }
        }
        self.gliding = still;
        self.patch = Patch::from_params(&self.current);
    }

    fn note_on(&mut self, note_id: u32, key: u8, velocity: f32) {
        self.age += 1;
        let age = self.age;
        let sr = self.sample_rate;
        let p = self.patch;
        match p.voice_mode {
            VoiceMode::Poly => {
                let any_held = self.voices.iter().any(|v| v.active && v.gate);
                let glide_from = match p.glide_mode {
                    GlideMode::Off => None,
                    GlideMode::Always => self.last_pitch,
                    GlideMode::Legato => self.last_pitch.filter(|_| any_held),
                };
                let slot = self.pick_voice(key);
                self.voices[slot].start(note_id, key, velocity, age, glide_from, true, &p, sr);
            }
            VoiceMode::Mono | VoiceMode::Legato => {
                let overlapping = self.held_len > 0;
                self.push_held(Held {
                    note_id,
                    key,
                    velocity,
                });
                let v = &mut self.voices[0];
                let sounding = v.active;
                let glide = match p.glide_mode {
                    GlideMode::Off => false,
                    GlideMode::Always => sounding,
                    GlideMode::Legato => sounding && overlapping,
                };
                let retrigger = !(p.voice_mode == VoiceMode::Legato && overlapping && sounding);
                let from = glide.then_some(v.pitch);
                v.start(note_id, key, velocity, age, from, retrigger, &p, sr);
            }
        }
        self.last_pitch = Some(key as f32);
    }

    /// A free voice, or the one to steal.
    fn pick_voice(&self, key: u8) -> usize {
        let count = self.patch.voice_count.min(MAX_VOICES);
        let pool = &self.voices[..count];
        if self.patch.steal == Steal::SameNote
            && let Some(i) = pool.iter().position(|v| v.active && v.key == key)
        {
            return i;
        }
        if let Some(i) = pool.iter().position(|v| !v.active) {
            return i;
        }
        // Released voices go first, quietest first.
        let quietest =
            |a: &(usize, &Voice), b: &(usize, &Voice)| a.1.level().total_cmp(&b.1.level());
        if let Some((i, _)) = pool
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_releasing())
            .min_by(quietest)
        {
            return i;
        }
        let chosen = match self.patch.steal {
            Steal::Quietest => pool.iter().enumerate().min_by(quietest),
            Steal::Oldest | Steal::SameNote => pool.iter().enumerate().min_by_key(|(_, v)| v.age),
        };
        chosen.map_or(0, |(i, _)| i)
    }

    fn push_held(&mut self, h: Held) {
        self.remove_held(h.note_id, h.key);
        if self.held_len == NOTE_STACK {
            self.held.copy_within(1.., 0);
            self.held_len -= 1;
        }
        self.held[self.held_len] = h;
        self.held_len += 1;
    }

    fn remove_held(&mut self, note_id: u32, key: u8) -> bool {
        let Some(i) = self.held[..self.held_len]
            .iter()
            .position(|h| h.note_id == note_id && h.key == key)
        else {
            return false;
        };
        self.held.copy_within(i + 1..self.held_len, i);
        self.held_len -= 1;
        true
    }

    fn note_off(&mut self, note_id: u32, key: u8) {
        let p = self.patch;
        if p.voice_mode == VoiceMode::Poly {
            let pedal = self.pedal;
            for v in self.voices.iter_mut().filter(|v| v.active && v.gate) {
                if v.note_id == note_id && v.key == key {
                    if pedal {
                        v.gate = false;
                        v.held_by_pedal = true;
                    } else {
                        v.release();
                    }
                }
            }
            return;
        }
        if !self.remove_held(note_id, key) {
            return;
        }
        let v = &mut self.voices[0];
        if !(v.active && v.gate && v.note_id == note_id && v.key == key) {
            return;
        }
        if self.held_len > 0 {
            // Back to the previous held key.
            let h = self.held[self.held_len - 1];
            self.age += 1;
            let from = (p.glide_mode != GlideMode::Off).then_some(v.pitch);
            let retrigger = p.voice_mode == VoiceMode::Mono;
            v.start(
                h.note_id,
                h.key,
                h.velocity,
                self.age,
                from,
                retrigger,
                &p,
                self.sample_rate,
            );
            self.last_pitch = Some(h.key as f32);
        } else if self.pedal {
            v.gate = false;
            v.held_by_pedal = true;
        } else {
            v.release();
        }
    }

    fn set_pedal(&mut self, down: bool) {
        self.pedal = down;
        if !down {
            for v in self
                .voices
                .iter_mut()
                .filter(|v| v.active && v.held_by_pedal)
            {
                v.release();
            }
        }
    }

    fn all_notes_off(&mut self) {
        self.pedal = false;
        self.held_len = 0;
        for v in self.voices.iter_mut().filter(|v| v.active) {
            v.release();
        }
    }

    fn midi(&mut self, data: [u8; 3]) {
        let value = data[2] as f32 / 127.0;
        match (data[0] & 0xF0, data[1]) {
            (0xB0, 64) => self.set_pedal(data[2] >= 64),
            (0xB0, 1) => self.modwheel = value,
            (0xB0, 123) => self.all_notes_off(),
            (0xD0, _) => self.aftertouch = data[1] as f32 / 127.0,
            (0xE0, _) => {
                let raw = ((data[2] as i32) << 7) | data[1] as i32;
                self.bend = ((raw - 8192) as f32 / 8192.0).clamp(-1.0, 1.0);
            }
            _ => {}
        }
    }

    /// Lines tempo-synced free LFOs up with the song position.
    fn sync_lfos(&mut self, transport: &TransportInfo) {
        if transport.bpm > 0.0 {
            self.bpm = transport.bpm;
        }
        if !transport.playing {
            return;
        }
        let beats = transport.position.as_beats_f64();
        for (l, lfo) in self.patch.lfo.iter().enumerate() {
            if lfo.sync_beats > 0.0 && !lfo.retrigger {
                self.free_phase[l] = (beats / lfo.sync_beats + lfo.phase as f64).rem_euclid(1.0);
            }
        }
    }

    fn lfo_rates(&self) -> [f32; 2] {
        std::array::from_fn(|l| {
            let lfo = &self.patch.lfo[l];
            if lfo.sync_beats > 0.0 {
                (self.bpm / 60.0 / lfo.sync_beats) as f32
            } else {
                lfo.rate
            }
        })
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let len = left.len();
        let mut start = 0;
        while start < len {
            let end = (start + CHUNK).min(len);
            let n = end - start;
            self.glide_params(n);
            let rates = self.lfo_rates();
            let mut free_lfo = [0.0f32; 2];
            for (l, lfo) in self.patch.lfo.iter().enumerate() {
                free_lfo[l] = lfo_value(lfo.shape, self.free_phase[l], &self.free_rand[l]);
                advance_lfo(
                    &mut self.free_phase[l],
                    &mut self.free_rand[l],
                    (rates[l] * n as f32 / self.sample_rate) as f64,
                    &mut self.rng,
                );
            }
            let (l, r) = (&mut left[start..end], &mut right[start..end]);
            l.fill(0.0);
            r.fill(0.0);
            let shared = Shared {
                patch: &self.patch,
                sample_rate: self.sample_rate,
                bend_semis: self.bend * self.patch.bend_range,
                modwheel: self.modwheel,
                aftertouch: self.aftertouch,
                free_lfo,
                lfo_rate: rates,
            };
            for v in self.voices.iter_mut().filter(|v| v.active) {
                v.render(&shared, l, r);
            }
            let (g0l, g0r) = self.out_gains;
            let (g1l, g1r) = self.target_out_gains();
            let inv = 1.0 / n as f32;
            let clip = self.patch.soft_clip;
            for (s, (x, y)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
                let f = (s + 1) as f32 * inv;
                *x *= g0l + (g1l - g0l) * f;
                *y *= g0r + (g1r - g0r) * f;
                if clip {
                    *x = soft_clip(*x);
                    *y = soft_clip(*y);
                }
            }
            self.out_gains = (g1l, g1r);
            start = end;
        }
    }
}

impl Processor for AnalogSynth {
    fn activate(&mut self, config: &ProcessConfig) {
        self.sample_rate = config.sample_rate as f32;
        self.allocate_voices();
        self.current = self.target;
        self.gliding = false;
        self.patch = Patch::from_params(&self.current);
        // Everything but the parameters starts afresh.
        self.age = 0;
        self.held_len = 0;
        self.pedal = false;
        self.last_pitch = None;
        self.bend = 0.0;
        self.modwheel = 0.0;
        self.aftertouch = 0.0;
        self.free_phase = [0.0; 2];
        self.free_rand = [[0.0; 2]; 2];
        self.out_gains = self.target_out_gains();
    }

    fn set_param(&mut self, index: u32, value: f32) {
        let i = index as usize;
        if i < PARAM_COUNT {
            self.target[i] = value.clamp(0.0, 1.0);
            self.current[i] = self.target[i];
            let old = self.patch;
            self.patch = Patch::from_params(&self.current);
            self.after_structural_change(&old);
            self.out_gains = self.target_out_gains();
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        let frames = ctx.frames;
        self.sync_lfos(ctx.transport);
        let (left, right) = ctx.output.stereo_mut();
        let mut pos = 0usize;
        for ev in ctx.events {
            let at = (ev.offset as usize).min(frames);
            if at > pos {
                self.render(&mut left[pos..at], &mut right[pos..at]);
                pos = at;
            }
            match ev.kind {
                EventKind::NoteOn {
                    note_id,
                    key,
                    velocity,
                } => self.note_on(note_id, key, velocity),
                EventKind::NoteOff { note_id, key } => self.note_off(note_id, key),
                EventKind::Param { index, value } => self.apply_param(index, value),
                EventKind::Midi1 { data } => self.midi(data),
                EventKind::AllNotesOff => self.all_notes_off(),
            }
        }
        if pos < frames {
            self.render(&mut left[pos..frames], &mut right[pos..frames]);
        }
        if self.voices.iter().all(|v| !v.active) && !self.gliding {
            ProcessStatus::Sleep
        } else {
            ProcessStatus::Continue
        }
    }
}
