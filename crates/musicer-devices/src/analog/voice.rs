//! One voice of the Analog synth: oscillators, sub and noise into two
//! filters and an amplifier, with per-voice envelopes, LFOs and modulation.
//!
//! Voices render in control blocks of at most [`CHUNK`] samples: envelopes,
//! LFOs, the mod matrix, pitches and filter coefficients update once per
//! block; oscillators, filters and the amplifier ramp run per sample.

use super::patch::{FilterKind, LfoShape, OscPatch, OscWave, Patch, Routing};
use musicer_dsp::blep::{self, Wave};
use musicer_dsp::{
    Envelope, Ladder, LadderCoefs, Rng, Svf, SvfCoefs, note_to_hz, pan_gains, soft_clip,
};
use std::f32::consts::SQRT_2;

pub const CHUNK: usize = 16;
pub const MAX_UNISON: usize = 16;

/// No hard-sync correction pending.
const NO_SYNC_STEP: (f32, f32) = (0.0, 0.0);

/// Overall voice level, leaving headroom for chords and unison.
const VOICE_GAIN: f32 = 0.25;

// Modulation sources (indices into `MOD_SOURCES`).
pub const SOURCE_COUNT: usize = 10;

// Modulation destinations (indices into `MOD_DESTS`).
pub const DEST_PITCH: usize = 1;
pub const DEST_OSC_PITCH: usize = 2; // + oscillator
pub const DEST_OSC_LEVEL: usize = 5; // + oscillator
pub const DEST_SHAPE: usize = 8;
pub const DEST_WIDTH: usize = 9;
pub const DEST_FM: usize = 10;
pub const DEST_DETUNE: usize = 11;
pub const DEST_SUB: usize = 12;
pub const DEST_NOISE: usize = 13;
pub const DEST_CUTOFF: usize = 14; // + 2 × filter
pub const DEST_RESO: usize = 15; // + 2 × filter
pub const DEST_AMP: usize = 18;
pub const DEST_PAN: usize = 19;
pub const DEST_LFO_RATE: usize = 20; // + LFO
pub const DEST_COUNT: usize = 22;

/// Formant frequencies of the vowels a, e, i, o, u (adult voice).
const VOWELS: [[f32; 3]; 5] = [
    [730.0, 1090.0, 2440.0],
    [530.0, 1840.0, 2480.0],
    [270.0, 2290.0, 3010.0],
    [570.0, 840.0, 2410.0],
    [300.0, 870.0, 2240.0],
];
const FORMANT_GAINS: [f32; 3] = [1.0, 0.6, 0.35];

/// What every voice reads during one control block.
pub struct Shared<'a> {
    pub patch: &'a Patch,
    pub sample_rate: f32,
    pub bend_semis: f32,
    pub modwheel: f32,
    pub aftertouch: f32,
    /// Values of the free-running (not retriggered) LFOs.
    pub free_lfo: [f32; 2],
    /// Current LFO rates in Hz (tempo-synced ones already converted).
    pub lfo_rate: [f32; 2],
}

/// Filter state for one channel. The comb's delay line is allocated when
/// the voice is created and never resized on the audio thread.
pub struct FilterState {
    svf: [Svf; 3],
    ladder: Ladder,
    comb: Vec<f32>,
    comb_pos: usize,
    comb_damp: f32,
}

impl FilterState {
    fn new(comb_len: usize) -> Self {
        Self {
            svf: [Svf::default(); 3],
            ladder: Ladder::default(),
            comb: vec![0.0; comb_len.max(4)],
            comb_pos: 0,
            comb_damp: 0.0,
        }
    }

    fn reset(&mut self) {
        self.svf = [Svf::default(); 3];
        self.ladder.reset();
        self.comb.fill(0.0);
        self.comb_pos = 0;
        self.comb_damp = 0.0;
    }

    /// Copies `other` without allocating.
    fn copy_from(&mut self, other: &FilterState) {
        self.svf = other.svf;
        self.ladder = other.ladder;
        self.comb.copy_from_slice(&other.comb);
        self.comb_pos = other.comb_pos;
        self.comb_damp = other.comb_damp;
    }
}

/// A filter's coefficients for one control block.
enum Coefs {
    Off,
    Ladder(LadderCoefs, bool),
    Svf(SvfCoefs, FilterKind, f32),
    Comb {
        delay: f32,
        feedback: f32,
        drive: f32,
    },
    Formant([SvfCoefs; 3], f32),
}

impl Coefs {
    fn new(kind: FilterKind, hz: f32, reso: f32, drive: f32, sr: f32) -> Self {
        match kind {
            FilterKind::Off => Coefs::Off,
            FilterKind::Ladder24 | FilterKind::Ladder12 => Coefs::Ladder(
                LadderCoefs::new(hz, reso, drive, sr),
                kind == FilterKind::Ladder24,
            ),
            FilterKind::LowPass
            | FilterKind::HighPass
            | FilterKind::BandPass
            | FilterKind::Notch
            | FilterKind::Peak => Coefs::Svf(SvfCoefs::new(hz, reso, sr), kind, drive),
            FilterKind::CombPlus | FilterKind::CombMinus => {
                let sign = if kind == FilterKind::CombPlus {
                    1.0
                } else {
                    -1.0
                };
                Coefs::Comb {
                    delay: sr / hz.max(20.0),
                    feedback: sign * 0.97 * reso,
                    drive,
                }
            }
            FilterKind::Formant => {
                // The cutoff sweeps through the vowels a-e-i-o-u.
                let pos = ((hz / 20.0).log2() / 1000f32.log2()).clamp(0.0, 1.0) * 4.0;
                let i = (pos as usize).min(3);
                let f = pos - i as f32;
                let q = 3.0 + 20.0 * reso;
                let band = |b: usize| {
                    let hz = VOWELS[i][b] + (VOWELS[i + 1][b] - VOWELS[i][b]) * f;
                    SvfCoefs::with_q(hz, q, sr)
                };
                Coefs::Formant([band(0), band(1), band(2)], drive)
            }
        }
    }

    fn is_off(&self) -> bool {
        matches!(self, Coefs::Off)
    }

    fn run(&self, st: &mut FilterState, buf: &mut [f32]) {
        let drive = |x: f32, d: f32| if d > 1.0001 { soft_clip(x * d) } else { x };
        match self {
            Coefs::Off => {}
            Coefs::Ladder(c, four_pole) => {
                for x in buf {
                    let (two, four) = st.ladder.process(c, *x);
                    *x = if *four_pole { four } else { two };
                }
            }
            Coefs::Svf(c, kind, d) => {
                for x in buf {
                    let o = st.svf[0].process(c, drive(*x, *d));
                    *x = match kind {
                        FilterKind::LowPass => o.low,
                        FilterKind::HighPass => o.high,
                        FilterKind::BandPass => o.band,
                        FilterKind::Notch => o.notch(),
                        _ => o.peak(),
                    };
                }
            }
            Coefs::Comb {
                delay,
                feedback,
                drive: d,
            } => {
                let len = st.comb.len();
                let delay = delay.clamp(2.0, (len - 2) as f32);
                let whole = delay as usize;
                let frac = delay - whole as f32;
                let out_gain = 1.0 - 0.5 * feedback.abs();
                for x in buf {
                    let i0 = (st.comb_pos + len - whole) % len;
                    let i1 = (i0 + len - 1) % len;
                    let delayed = st.comb[i0] + (st.comb[i1] - st.comb[i0]) * frac;
                    // A gentle low-pass in the loop makes repeats darker.
                    st.comb_damp += (delayed - st.comb_damp) * 0.7;
                    let y = drive(*x, *d) + feedback * st.comb_damp;
                    st.comb[st.comb_pos] = y;
                    st.comb_pos = (st.comb_pos + 1) % len;
                    *x = y * out_gain;
                }
            }
            Coefs::Formant(bands, d) => {
                for x in buf {
                    let input = drive(*x, *d);
                    let mut y = 0.0;
                    for b in 0..3 {
                        let o = st.svf[b].process(&bands[b], input);
                        y += o.band * bands[b].damping() * FORMANT_GAINS[b];
                    }
                    *x = y * 2.0;
                }
            }
        }
    }
}

/// One oscillator's unison layout for a control block.
#[derive(Clone, Copy)]
struct Unison {
    count: usize,
    dt: [f32; MAX_UNISON],
    left: [f32; MAX_UNISON],
    right: [f32; MAX_UNISON],
}

pub struct Voice {
    pub active: bool,
    pub note_id: u32,
    pub key: u8,
    pub velocity: f32,
    pub age: u64,
    /// The key is down.
    pub gate: bool,
    /// Released while the sustain pedal was down.
    pub held_by_pedal: bool,

    /// Current pitch in semitones (MIDI note numbers); glides to `target`.
    pub pitch: f32,
    target: f32,
    glide_step: f32,

    phases: [[f32; MAX_UNISON]; 3],
    /// Per unison voice: (step, samples since it) still to smooth after a
    /// sync reset, carried into the next block when the reset falls on a
    /// block's last sample.
    sync_pending: [[(f32, f32); MAX_UNISON]; 3],
    /// Osc 1 at its center pitch: the source for sync, FM and ring.
    master: f32,
    sub: f32,

    env: [Envelope; 3],
    amp_prev: f32,

    lfo_phase: [f64; 2],
    lfo_rand: [[f32; 2]; 2],
    lfo_age: f32,
    rand_note: f32,
    /// Per-note drift: three oscillator pitch offsets and a cutoff offset.
    drift: [f32; 4],

    rng: Rng,
    noise_lp: f32,
    filters: [[FilterState; 2]; 2],
    was_stereo: bool,
}

impl Voice {
    pub fn new(seed: u32, comb_len: usize) -> Self {
        Self {
            active: false,
            note_id: 0,
            key: 0,
            velocity: 0.0,
            age: 0,
            gate: false,
            held_by_pedal: false,
            pitch: 60.0,
            target: 60.0,
            glide_step: 0.0,
            phases: [[0.0; MAX_UNISON]; 3],
            sync_pending: [[NO_SYNC_STEP; MAX_UNISON]; 3],
            master: 0.0,
            sub: 0.0,
            env: [Envelope::default(); 3],
            amp_prev: 0.0,
            lfo_phase: [0.0; 2],
            lfo_rand: [[0.0; 2]; 2],
            lfo_age: 0.0,
            rand_note: 0.0,
            drift: [0.0; 4],
            rng: Rng::new(seed.wrapping_mul(2_654_435_761).max(1)),
            noise_lp: 0.0,
            filters: [
                [FilterState::new(comb_len), FilterState::new(comb_len)],
                [FilterState::new(comb_len), FilterState::new(comb_len)],
            ],
            was_stereo: false,
        }
    }

    /// Amplitude envelope level, for "quietest" voice stealing.
    pub fn level(&self) -> f32 {
        self.env[0].level()
    }

    pub fn is_releasing(&self) -> bool {
        !self.gate && !self.held_by_pedal
    }

    /// Starts a note. On a voice that is still sounding (stolen, or mono)
    /// oscillators and filters keep running and the envelopes restart from
    /// their current levels, so nothing clicks. `glide_from` starts the
    /// pitch elsewhere and glides to `key`; `retrigger` false (legato)
    /// leaves envelopes and LFOs alone.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &mut self,
        note_id: u32,
        key: u8,
        velocity: f32,
        age: u64,
        glide_from: Option<f32>,
        retrigger: bool,
        p: &Patch,
        sr: f32,
    ) {
        if !self.active {
            for f in self.filters.iter_mut().flatten() {
                f.reset();
            }
            for env in &mut self.env {
                env.reset();
            }
            self.amp_prev = 0.0;
            self.noise_lp = 0.0;
            self.sync_pending = [[NO_SYNC_STEP; MAX_UNISON]; 3];
            self.init_phases(p);
        }
        self.active = true;
        self.note_id = note_id;
        self.key = key;
        self.velocity = velocity.clamp(0.0, 1.0);
        self.age = age;
        self.gate = true;
        self.held_by_pedal = false;
        self.target = key as f32;
        match glide_from {
            Some(from) if p.glide_time > 0.0 => {
                self.pitch = from;
                let per_sample = 1.0 / (p.glide_time * sr);
                self.glide_step = if p.glide_by_rate {
                    12.0 * per_sample
                } else {
                    (self.target - from).abs() * per_sample
                };
            }
            _ => self.pitch = self.target,
        }
        if retrigger {
            for env in &mut self.env {
                env.gate_on();
            }
            for (l, lfo) in p.lfo.iter().enumerate() {
                if lfo.retrigger {
                    self.lfo_phase[l] = lfo.phase as f64;
                    self.lfo_rand[l] = [self.rng.bipolar(), self.rng.bipolar()];
                }
            }
            self.lfo_age = 0.0;
            self.rand_note = self.rng.bipolar();
            for (i, d) in self.drift.iter_mut().enumerate() {
                let depth = if i < 3 { 0.15 } else { 1.5 };
                *d = self.rng.bipolar() * p.drift * depth;
            }
            for (o, osc) in p.osc.iter().enumerate() {
                if osc.reset_phase {
                    self.reset_osc_phases(o);
                }
            }
        }
    }

    fn init_phases(&mut self, p: &Patch) {
        for (o, osc) in p.osc.iter().enumerate() {
            if osc.reset_phase {
                self.reset_osc_phases(o);
            } else {
                for ph in &mut self.phases[o] {
                    *ph = self.rng.unit();
                }
            }
        }
        self.master = 0.0;
        self.sub = 0.0;
    }

    /// Phase 0 for the first unison voice; the others spread evenly (by
    /// the golden ratio) so unison never starts as one loud, phased voice.
    fn reset_osc_phases(&mut self, o: usize) {
        for (j, ph) in self.phases[o].iter_mut().enumerate() {
            *ph = (j as f32 * 0.618_034).fract();
        }
        if o == 0 {
            self.master = 0.0;
            self.sub = 0.0;
        }
    }

    pub fn release(&mut self) {
        self.gate = false;
        self.held_by_pedal = false;
        for env in &mut self.env {
            env.gate_off();
        }
    }

    /// Renders and adds `out_l.len()` (≤ [`CHUNK`]) samples.
    pub fn render(&mut self, sh: &Shared<'_>, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(CHUNK);
        let nf = n as f32;
        let p = sh.patch;
        let sr = sh.sample_rate;

        // Control-rate modulation.
        let amp_env = self.env[0].advance(&p.env[0], nf, sr);
        let env2 = self.env[1].advance(&p.env[1], nf, sr);
        let env3 = self.env[2].advance(&p.env[2], nf, sr);
        let mut lfo = [0.0f32; 2];
        for (l, lp) in p.lfo.iter().enumerate() {
            let raw = if lp.retrigger {
                lfo_value(lp.shape, self.lfo_phase[l], &self.lfo_rand[l])
            } else {
                sh.free_lfo[l]
            };
            let fade = if lp.fade > 0.0 {
                (self.lfo_age / lp.fade).min(1.0)
            } else {
                1.0
            };
            lfo[l] = raw * fade;
        }
        self.lfo_age += nf / sr;
        let sources: [f32; SOURCE_COUNT] = [
            0.0,
            env2,
            env3,
            lfo[0],
            lfo[1],
            self.velocity,
            (self.key as f32 - 60.0) / 48.0,
            sh.modwheel,
            sh.aftertouch,
            self.rand_note,
        ];
        let mut d = [0.0f32; DEST_COUNT];
        for m in &p.mods {
            if m.source != 0 && m.dest != 0 {
                d[m.dest] += sources[m.source] * m.amount;
            }
        }
        for (l, lp) in p.lfo.iter().enumerate() {
            if lp.retrigger {
                let rate = sh.lfo_rate[l] * (d[DEST_LFO_RATE + l] * 4.0).exp2();
                advance_lfo(
                    &mut self.lfo_phase[l],
                    &mut self.lfo_rand[l],
                    (rate * nf / sr) as f64,
                    &mut self.rng,
                );
            }
        }
        if self.pitch != self.target {
            let step = self.glide_step * nf;
            let diff = self.target - self.pitch;
            if diff.abs() <= step || step <= 0.0 {
                self.pitch = self.target;
            } else {
                self.pitch += step.copysign(diff);
            }
        }
        let base = self.pitch + sh.bend_semis + d[DEST_PITCH] * 24.0;
        let split = p.routing == Routing::Split;
        let max_dt = 0.45;

        // Buses: A (and B when the filters are split) per channel.
        let mut bus = [[[0.0f32; CHUNK]; 2]; 2];
        let levels: [f32; 3] =
            std::array::from_fn(|o| (p.osc[o].level + d[DEST_OSC_LEVEL + o]).clamp(0.0, 1.0));
        let stereo =
            p.osc.iter().zip(&levels).any(|(o, &level)| {
                level > 0.0 && (o.pan != 0.0 || (o.unison > 1 && o.spread > 0.0))
            });
        if stereo && !self.was_stereo {
            for f in &mut self.filters {
                let (l, r) = f.split_at_mut(1);
                r[0].copy_from(&l[0]);
            }
        }
        self.was_stereo = stereo;

        // Osc 1 at center pitch, for sync, FM and ring.
        let fm_mod = d[DEST_FM];
        let needs_master = p.osc[1..]
            .iter()
            .zip(&levels[1..])
            .any(|(o, &level)| level > 0.0 && (o.sync || o.ring > 0.0 || o.fm + fm_mod > 0.0));
        let mut m_out = [0.0f32; CHUNK];
        let mut m_wrap = [-1.0f32; CHUNK];
        let osc1 = &p.osc[0];
        let shape_mod = d[DEST_SHAPE];
        let width_mod = d[DEST_WIDTH] * 0.45;
        if needs_master {
            let note = base + osc1.transpose + d[DEST_OSC_PITCH] * 24.0 + self.drift[0];
            let dt = (note_to_hz(note) / sr).min(max_dt);
            let pw = (osc1.pw + width_mod).clamp(0.02, 0.98);
            let shape = (osc1.shape + shape_mod).clamp(0.0, 1.0);
            for s in 0..n {
                m_out[s] = osc_sample(osc1.wave, self.master, dt, pw, shape);
                self.master += dt;
                if self.master >= 1.0 {
                    self.master -= 1.0;
                    m_wrap[s] = self.master / dt;
                }
            }
        }

        // Oscillators.
        let detune_mod = d[DEST_DETUNE];
        for (o, osc) in p.osc.iter().enumerate() {
            let level = levels[o];
            if level <= 0.0 {
                self.sync_pending[o] = [NO_SYNC_STEP; MAX_UNISON];
                continue;
            }
            let note = base + osc.transpose + d[DEST_OSC_PITCH + o] * 24.0 + self.drift[o];
            let uni = unison_layout(osc, note, (osc.detune + detune_mod).clamp(0.0, 1.0), sr);
            let pw = (osc.pw + width_mod).clamp(0.02, 0.98);
            let shape = (osc.shape + shape_mod).clamp(0.0, 1.0);
            let fm = if o > 0 {
                let f = (osc.fm + fm_mod).clamp(0.0, 1.0);
                f * f * 2.0
            } else {
                0.0
            };
            let ring = if o > 0 { osc.ring } else { 0.0 };
            let sync = o > 0 && osc.sync;
            let target = if split && o > 0 { 1 } else { 0 };
            let [bl, br] = &mut bus[target];
            for j in 0..uni.count {
                let dt = uni.dt[j];
                let (gl, gr) = (uni.left[j] * level, uni.right[j] * level);
                let mut phase = self.phases[o][j];
                let mut pending = self.sync_pending[o][j];
                for s in 0..n {
                    let t = if fm > 0.0 {
                        let t = phase + fm * m_out[s];
                        t - t.floor()
                    } else {
                        phase
                    };
                    let mut y = osc_sample(osc.wave, t, dt, pw, shape);
                    if pending.0 != 0.0 {
                        y -= pending.0 * blep::blep_after(pending.1);
                        pending = NO_SYNC_STEP;
                    }
                    if ring > 0.0 {
                        y *= 1.0 - ring + ring * m_out[s];
                    }
                    if stereo {
                        bl[s] += y * gl;
                        br[s] += y * gr;
                    } else {
                        bl[s] += y * gl;
                    }
                    if sync && m_wrap[s] >= 0.0 {
                        let x = m_wrap[s];
                        let at_reset = phase + dt * (1.0 - x);
                        let before = at_reset - at_reset.floor();
                        let jump = osc_naive(osc.wave, 0.0, pw, shape)
                            - osc_naive(osc.wave, before, pw, shape);
                        pending = (jump - osc_natural_step(osc.wave, shape), x);
                        phase = x * dt;
                    } else {
                        phase += dt;
                        if phase >= 1.0 {
                            phase -= 1.0;
                        }
                    }
                }
                self.phases[o][j] = phase;
                self.sync_pending[o][j] = pending;
            }
        }

        // Sub oscillator (follows osc 1) and noise.
        let sub_level = (p.sub_level + d[DEST_SUB]).clamp(0.0, 1.0);
        if sub_level > 0.0 {
            let note = base + osc1.transpose + p.sub_octave + self.drift[0];
            let dt = (note_to_hz(note) / sr).min(max_dt);
            let [bl, br] = &mut bus[0];
            for s in 0..n {
                let y = blep::sample(p.sub_wave, self.sub, dt, 0.5) * sub_level;
                bl[s] += y;
                if stereo {
                    br[s] += y;
                }
                self.sub += dt;
                if self.sub >= 1.0 {
                    self.sub -= 1.0;
                }
            }
        }
        let noise_level = (p.noise_level + d[DEST_NOISE]).clamp(0.0, 1.0);
        if noise_level > 0.0 {
            let c = 0.02 + 0.98 * p.noise_color * p.noise_color;
            let gain = noise_level * (1.0 + 2.0 * (1.0 - p.noise_color));
            let [bl, br] = &mut bus[usize::from(split)];
            for s in 0..n {
                let white = self.rng.bipolar();
                self.noise_lp += (white - self.noise_lp) * c;
                let y = self.noise_lp * gain;
                bl[s] += y;
                if stereo {
                    br[s] += y;
                }
            }
        }

        // Filters.
        let coefs = |f: usize| {
            let fp = &p.filter[f];
            if fp.kind == FilterKind::Off {
                return Coefs::Off;
            }
            let note = fp.cutoff_note
                + fp.keytrack * (self.pitch - 60.0)
                + fp.env * 96.0 * env2
                + d[DEST_CUTOFF + 2 * f] * 96.0
                + self.drift[3];
            let hz = note_to_hz(note.clamp(0.0, 140.0)).clamp(20.0, 0.45 * sr);
            let reso = (fp.reso + d[DEST_RESO + 2 * f]).clamp(0.0, 1.0);
            Coefs::new(fp.kind, hz, reso, fp.drive, sr)
        };
        let (c1, c2) = (coefs(0), coefs(1));
        let channels = if stereo { 2 } else { 1 };
        let [bus_a, bus_b] = &mut bus;
        for ch in 0..channels {
            let a = &mut bus_a[ch][..n];
            let b = &mut bus_b[ch][..n];
            let [s1, s2] = &mut self.filters;
            match p.routing {
                Routing::Serial => {
                    c1.run(&mut s1[ch], a);
                    c2.run(&mut s2[ch], a);
                }
                Routing::Parallel => {
                    if !c1.is_off() && !c2.is_off() {
                        b.copy_from_slice(a);
                        c1.run(&mut s1[ch], a);
                        c2.run(&mut s2[ch], b);
                        for (x, y) in a.iter_mut().zip(b.iter()) {
                            *x += *y;
                        }
                    } else {
                        c1.run(&mut s1[ch], a);
                        c2.run(&mut s2[ch], a);
                    }
                }
                Routing::Split => {
                    c1.run(&mut s1[ch], a);
                    c2.run(&mut s2[ch], b);
                    for (x, y) in a.iter_mut().zip(b.iter()) {
                        *x += *y;
                    }
                }
            }
        }

        // Amplifier and pan.
        let vel_gain = 1.0 - p.amp_velocity + p.amp_velocity * self.velocity * self.velocity;
        let amp = amp_env * vel_gain * (1.0 + d[DEST_AMP]).clamp(0.0, 2.0) * VOICE_GAIN;
        let step = (amp - self.amp_prev) / nf;
        let (pl, pr) = pan_gains(d[DEST_PAN].clamp(-1.0, 1.0));
        let (pl, pr) = (pl * SQRT_2, pr * SQRT_2);
        let right_src = if stereo { 1 } else { 0 };
        for s in 0..n {
            let g = self.amp_prev + step * (s + 1) as f32;
            out_l[s] += bus_a[0][s] * g * pl;
            out_r[s] += bus_a[right_src][s] * g * pr;
        }
        self.amp_prev = amp;
        if self.env[0].is_idle() {
            self.active = false;
            self.amp_prev = 0.0;
        }
    }
}

fn unison_layout(osc: &OscPatch, note: f32, detune: f32, sr: f32) -> Unison {
    let count = osc.unison.clamp(1, MAX_UNISON);
    let mut u = Unison {
        count,
        dt: [0.0; MAX_UNISON],
        left: [0.0; MAX_UNISON],
        right: [0.0; MAX_UNISON],
    };
    let mut gains = [1.0f32; MAX_UNISON];
    let mut power = 0.0;
    for (j, gain) in gains.iter_mut().enumerate().take(count) {
        let x = if count == 1 {
            0.0
        } else {
            2.0 * j as f32 / (count - 1) as f32 - 1.0
        };
        // The one or two voices nearest the center stay at full level; the
        // others follow Blend.
        let center = count == 1 || x.abs() <= 1.0 / (count - 1) as f32 + 1e-4;
        *gain = if center { 1.0 } else { osc.blend };
        power += *gain * *gain;
        let hz = note_to_hz(note + x * 0.75 * detune * detune);
        u.dt[j] = (hz / sr).min(0.45);
        let (l, r) = pan_gains((osc.pan + x * osc.spread).clamp(-1.0, 1.0));
        u.left[j] = l * SQRT_2;
        u.right[j] = r * SQRT_2;
    }
    let norm = 1.0 / power.max(1e-6).sqrt();
    for j in 0..count {
        u.left[j] *= gains[j] * norm;
        u.right[j] *= gains[j] * norm;
    }
    u
}

const MORPH: [Wave; 4] = [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Pulse];

/// Position in the sine → triangle → saw → pulse morph: (from, to, mix).
#[inline]
fn morph_pos(shape: f32) -> (Wave, Wave, f32) {
    let x = shape.clamp(0.0, 1.0) * 3.0;
    let i = (x as usize).min(2);
    (MORPH[i], MORPH[i + 1], x - i as f32)
}

#[inline]
fn osc_sample(wave: OscWave, t: f32, dt: f32, pw: f32, shape: f32) -> f32 {
    match wave {
        OscWave::Basic(w) => blep::sample(w, t, dt, pw),
        OscWave::Morph => {
            let (a, b, f) = morph_pos(shape);
            let ya = blep::sample(a, t, dt, pw);
            if f <= 0.0 {
                ya
            } else {
                ya + (blep::sample(b, t, dt, pw) - ya) * f
            }
        }
    }
}

fn osc_naive(wave: OscWave, t: f32, pw: f32, shape: f32) -> f32 {
    match wave {
        OscWave::Basic(w) => blep::naive(w, t, pw),
        OscWave::Morph => {
            let (a, b, f) = morph_pos(shape);
            let ya = blep::naive(a, t, pw);
            ya + (blep::naive(b, t, pw) - ya) * f
        }
    }
}

fn osc_natural_step(wave: OscWave, shape: f32) -> f32 {
    match wave {
        OscWave::Basic(w) => blep::natural_step(w),
        OscWave::Morph => {
            let (a, b, f) = morph_pos(shape);
            let sa = blep::natural_step(a);
            sa + (blep::natural_step(b) - sa) * f
        }
    }
}

/// LFO output (-1..1) at `phase`; `rand` holds the previous and next random
/// values for the random shapes.
pub fn lfo_value(shape: LfoShape, phase: f64, rand: &[f32; 2]) -> f32 {
    let t = phase as f32;
    match shape {
        LfoShape::Sine => (t * std::f32::consts::TAU).sin(),
        LfoShape::Triangle => {
            let u = (t + 0.25).fract();
            1.0 - 4.0 * (u - 0.5).abs()
        }
        LfoShape::SawUp => 2.0 * t - 1.0,
        LfoShape::SawDown => 1.0 - 2.0 * t,
        LfoShape::Square => {
            if t < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        LfoShape::SampleHold => rand[1],
        LfoShape::Smooth => {
            let s = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
            rand[0] + (rand[1] - rand[0]) * s
        }
    }
}

/// Advances an LFO phase; each new cycle draws a new random value.
pub fn advance_lfo(phase: &mut f64, rand: &mut [f32; 2], inc: f64, rng: &mut Rng) {
    *phase += inc.max(0.0);
    while *phase >= 1.0 {
        *phase -= 1.0;
        rand[0] = rand[1];
        rand[1] = rng.bipolar();
    }
}
