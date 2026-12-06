//! "Sine": a polyphonic sine instrument with an ADSR envelope and a touch of
//! added harmonics. M0's only instrument.

use musicer_dsp::{Adsr, AdsrParams, LinearSmoother, SinePhase, db_to_gain, midi_to_hz};
use musicer_engine_api::{
    DeviceDescriptor, DeviceRole, EventKind, ParamDesc, ParamMapping, ProcessConfig,
    ProcessContext, ProcessStatus, Processor,
};

pub const TYPE_ID: &str = "musicer.sine";
pub const VOICES: usize = 16;

const ATTACK: u32 = 0;
const DECAY: u32 = 1;
const SUSTAIN: u32 = 2;
const RELEASE: u32 = 3;
const HARMONICS: u32 = 4;
const GAIN: u32 = 5;

const TIME: ParamMapping = ParamMapping::Exponential {
    min: 0.001,
    max: 10.0,
};

pub static DESCRIPTOR: DeviceDescriptor = DeviceDescriptor {
    type_id: TYPE_ID,
    name: "Sine",
    version: 1,
    role: DeviceRole::Instrument,
    params: &[
        ParamDesc {
            key: "amp.attack",
            name: "Attack",
            default: 0.01,
            mapping: TIME,
            unit: "s",
        },
        ParamDesc {
            key: "amp.decay",
            name: "Decay",
            default: 0.251_188_6,
            mapping: TIME,
            unit: "s",
        },
        ParamDesc {
            key: "amp.sustain",
            name: "Sustain",
            default: 0.6,
            mapping: ParamMapping::Linear { min: 0.0, max: 1.0 },
            unit: "%",
        },
        ParamDesc {
            key: "amp.release",
            name: "Release",
            default: 0.251_188_6,
            mapping: TIME,
            unit: "s",
        },
        ParamDesc {
            key: "osc.harmonics",
            name: "Harmonics",
            default: 0.25,
            mapping: ParamMapping::Linear { min: 0.0, max: 1.0 },
            unit: "%",
        },
        ParamDesc {
            key: "out.gain",
            name: "Gain",
            default: 0.0,
            mapping: ParamMapping::Decibels {
                min: -48.0,
                max: 12.0,
            },
            unit: "dB",
        },
    ],
    groups: &[],
};

#[derive(Clone, Copy)]
struct Voice {
    note_id: u32,
    key: u8,
    amp: f32,
    osc: SinePhase,
    env: Adsr,
    /// Released while the sustain pedal was down.
    held_by_pedal: bool,
    age: u64,
}

pub struct SineSynth {
    params: [f32; 6],
    sample_rate: f32,
    voices: [Option<Voice>; VOICES],
    age: u64,
    sustain_pedal: bool,
    gain: LinearSmoother,
    harmonics: LinearSmoother,
}

impl Default for SineSynth {
    fn default() -> Self {
        Self::new()
    }
}

impl SineSynth {
    pub fn new() -> Self {
        let mut params = [0.0; 6];
        for (p, d) in params.iter_mut().zip(DESCRIPTOR.params) {
            *p = d.normalized_default();
        }
        let mut s = Self {
            params,
            sample_rate: 48_000.0,
            voices: [None; VOICES],
            age: 0,
            sustain_pedal: false,
            gain: LinearSmoother::new(0.0),
            harmonics: LinearSmoother::new(0.0),
        };
        s.gain.reset(s.target_gain());
        s.harmonics.reset(s.plain(HARMONICS));
        s
    }

    fn plain(&self, index: u32) -> f32 {
        DESCRIPTOR.params[index as usize]
            .mapping
            .to_plain(self.params[index as usize])
    }

    fn adsr(&self) -> AdsrParams {
        AdsrParams {
            attack: self.plain(ATTACK),
            decay: self.plain(DECAY),
            sustain: self.plain(SUSTAIN),
            release: self.plain(RELEASE),
        }
    }

    fn target_gain(&self) -> f32 {
        db_to_gain(self.plain(GAIN))
    }

    fn ramp_samples(&self) -> u32 {
        (self.sample_rate * 0.01) as u32
    }

    fn apply_param(&mut self, index: u32, value: f32) {
        let Some(p) = self.params.get_mut(index as usize) else {
            return;
        };
        *p = value.clamp(0.0, 1.0);
        match index {
            ATTACK | DECAY | SUSTAIN | RELEASE => {
                let adsr = self.adsr();
                let sr = self.sample_rate;
                for v in self.voices.iter_mut().flatten() {
                    v.env.set_params(adsr, sr);
                }
            }
            HARMONICS => {
                let h = self.plain(HARMONICS);
                let ramp = self.ramp_samples();
                self.harmonics.set_target(h, ramp);
            }
            GAIN => {
                let g = self.target_gain();
                let ramp = self.ramp_samples();
                self.gain.set_target(g, ramp);
            }
            _ => {}
        }
    }

    fn note_on(&mut self, note_id: u32, key: u8, velocity: f32) {
        self.age += 1;
        let slot = match self.voices.iter().position(Option::is_none) {
            Some(i) => i,
            // Steal the oldest voice; its envelope restarts from its current
            // level, so there is no click.
            None => (0..VOICES)
                .min_by_key(|&i| self.voices[i].map_or(0, |v| v.age))
                .unwrap_or(0),
        };
        let mut env = match self.voices[slot] {
            Some(v) => v.env,
            None => Adsr::new(self.adsr(), self.sample_rate),
        };
        env.set_params(self.adsr(), self.sample_rate);
        env.gate_on();
        let mut osc = match self.voices[slot] {
            Some(v) => v.osc,
            None => SinePhase::default(),
        };
        osc.set_frequency(midi_to_hz(key as f32) as f64, self.sample_rate as f64);
        self.voices[slot] = Some(Voice {
            note_id,
            key,
            amp: 0.3 * velocity.clamp(0.0, 1.0).powf(1.5),
            osc,
            env,
            held_by_pedal: false,
            age: self.age,
        });
    }

    fn note_off(&mut self, note_id: u32, key: u8) {
        let pedal = self.sustain_pedal;
        for v in self.voices.iter_mut().flatten() {
            if v.note_id == note_id && v.key == key && !v.env.is_releasing() {
                if pedal {
                    v.held_by_pedal = true;
                } else {
                    v.env.gate_off();
                }
            }
        }
    }

    fn set_pedal(&mut self, down: bool) {
        self.sustain_pedal = down;
        if !down {
            for v in self.voices.iter_mut().flatten() {
                if v.held_by_pedal {
                    v.held_by_pedal = false;
                    v.env.gate_off();
                }
            }
        }
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let g = self.gain.next();
            let h = self.harmonics.next();
            let mut sum = 0.0f32;
            for slot in self.voices.iter_mut() {
                let Some(v) = slot else { continue };
                let p = v.osc.next_radians();
                let wave = p.sin() + h as f64 * (0.35 * (2.0 * p).sin() + 0.18 * (3.0 * p).sin());
                sum += wave as f32 * v.env.next() * v.amp;
                if v.env.is_idle() {
                    *slot = None;
                }
            }
            let s = sum * g;
            *l = s;
            *r = s;
        }
    }
}

impl Processor for SineSynth {
    fn activate(&mut self, config: &ProcessConfig) {
        self.sample_rate = config.sample_rate as f32;
        self.voices = [None; VOICES];
        self.gain.reset(self.target_gain());
        self.harmonics.reset(self.plain(HARMONICS));
    }

    fn set_param(&mut self, index: u32, value: f32) {
        self.apply_param(index, value);
        self.gain.reset(self.target_gain());
        self.harmonics.reset(self.plain(HARMONICS));
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
        let frames = ctx.frames;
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
                EventKind::Midi1 {
                    data: [status, 64, value],
                } if status & 0xF0 == 0xB0 => self.set_pedal(value >= 64),
                EventKind::Midi1 { .. } => {}
                EventKind::AllNotesOff => {
                    self.sustain_pedal = false;
                    for v in self.voices.iter_mut().flatten() {
                        v.held_by_pedal = false;
                        v.env.gate_off();
                    }
                }
            }
        }
        if pos < frames {
            self.render(&mut left[pos..frames], &mut right[pos..frames]);
        }
        if self.voices.iter().all(Option::is_none) && self.gain.is_settled() {
            ProcessStatus::Sleep
        } else {
            ProcessStatus::Continue
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musicer_engine_api::{AudioBuffer, Event, TransportInfo};

    const SR: f64 = 48_000.0;
    const BLOCK: usize = 512;

    struct Harness {
        synth: SineSynth,
        input: AudioBuffer,
        output: AudioBuffer,
        recorded: Vec<f32>,
    }

    impl Harness {
        fn new() -> Self {
            let mut synth = SineSynth::new();
            synth.activate(&ProcessConfig {
                sample_rate: SR,
                max_block: BLOCK,
            });
            Self {
                synth,
                input: AudioBuffer::new(2, BLOCK),
                output: AudioBuffer::new(2, BLOCK),
                recorded: Vec::new(),
            }
        }

        fn block(&mut self, events: &[Event]) -> ProcessStatus {
            let transport = TransportInfo::default();
            let status = self.synth.process(&mut ProcessContext {
                input: &self.input,
                output: &mut self.output,
                events,
                transport: &transport,
                frames: BLOCK,
            });
            self.recorded
                .extend_from_slice(&self.output.channel(0)[..BLOCK]);
            status
        }
    }

    fn on(offset: u32, key: u8) -> Event {
        Event {
            offset,
            kind: EventKind::NoteOn {
                note_id: key as u32,
                key,
                velocity: 1.0,
            },
        }
    }

    fn off(offset: u32, key: u8) -> Event {
        Event {
            offset,
            kind: EventKind::NoteOff {
                note_id: key as u32,
                key,
            },
        }
    }

    #[test]
    fn plays_a4_at_440_hz_and_starts_on_its_offset() {
        let mut h = Harness::new();
        h.synth.set_param(HARMONICS, 0.0);
        h.block(&[on(100, 69)]);
        assert!(
            h.recorded[..100].iter().all(|s| *s == 0.0),
            "silent before the note"
        );
        assert!(h.recorded[101..].iter().any(|s| *s != 0.0));
        for _ in 0..110 {
            h.block(&[]);
        }
        // Count rising zero crossings over one second after the attack.
        let sec = &h.recorded[4800..4800 + 48_000];
        let cycles = sec.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((439..=441).contains(&cycles), "{cycles} Hz");
    }

    #[test]
    fn releases_then_sleeps() {
        let mut h = Harness::new();
        assert_eq!(h.block(&[]), ProcessStatus::Sleep, "idle synth sleeps");
        assert_eq!(h.block(&[on(0, 60)]), ProcessStatus::Continue);
        h.block(&[off(0, 60)]);
        let mut status = ProcessStatus::Continue;
        for _ in 0..1000 {
            status = h.block(&[]);
            if status == ProcessStatus::Sleep {
                break;
            }
        }
        assert_eq!(status, ProcessStatus::Sleep);
        assert_eq!(h.block(&[]), ProcessStatus::Sleep);
        assert!(h.output.is_silent(BLOCK), "silent after reporting Sleep");
    }

    #[test]
    fn sustain_pedal_holds_released_notes() {
        let mut h = Harness::new();
        let pedal = |down| Event {
            offset: 0,
            kind: EventKind::sustain(down),
        };
        h.block(&[pedal(true), on(0, 60)]);
        h.block(&[off(0, 60)]);
        for _ in 0..200 {
            h.block(&[]);
        }
        assert!(
            h.synth
                .voices
                .iter()
                .flatten()
                .any(|v| !v.env.is_releasing()),
            "still held"
        );
        h.block(&[pedal(false)]);
        assert!(
            h.synth
                .voices
                .iter()
                .flatten()
                .all(|v| v.env.is_releasing())
        );
    }

    #[test]
    fn voice_stealing_keeps_polyphony_bounded() {
        let mut h = Harness::new();
        let events: Vec<Event> = (0..40).map(|i| on(i, 40 + i as u8)).collect();
        h.block(&events);
        assert_eq!(h.synth.voices.iter().flatten().count(), VOICES);
        let newest = h
            .synth
            .voices
            .iter()
            .flatten()
            .map(|v| v.key)
            .max()
            .unwrap();
        assert_eq!(newest, 79);
        assert!(h.recorded.iter().all(|s| s.abs() < 2.0), "no runaway level");
    }

    #[test]
    fn descriptor_keys_are_unique_and_defaults_valid() {
        let keys: std::collections::HashSet<_> = DESCRIPTOR.params.iter().map(|p| p.key).collect();
        assert_eq!(keys.len(), DESCRIPTOR.params.len());
        assert!(
            DESCRIPTOR
                .params
                .iter()
                .all(|p| (0.0..=1.0).contains(&p.normalized_default()))
        );
    }
}
