//! Plain parameter values in the form the voices use, rebuilt from the
//! normalized parameters whenever they change.

use super::params::*;
use musicer_dsp::blep::Wave;
use musicer_dsp::{EnvParams, db_to_gain, hz_to_note};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscWave {
    Basic(Wave),
    /// Sine → triangle → saw → pulse, chosen by Shape.
    Morph,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OscPatch {
    pub wave: OscWave,
    pub shape: f32,
    pub pw: f32,
    /// Octave, semitones and fine tuning, in semitones.
    pub transpose: f32,
    pub level: f32,
    pub pan: f32,
    pub reset_phase: bool,
    pub unison: usize,
    pub detune: f32,
    pub spread: f32,
    pub blend: f32,
    pub sync: bool,
    pub fm: f32,
    pub ring: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Off,
    Ladder24,
    Ladder12,
    LowPass,
    HighPass,
    BandPass,
    Notch,
    Peak,
    CombPlus,
    CombMinus,
    Formant,
}

const FILTER_KINDS: [FilterKind; 11] = [
    FilterKind::Off,
    FilterKind::Ladder24,
    FilterKind::Ladder12,
    FilterKind::LowPass,
    FilterKind::HighPass,
    FilterKind::BandPass,
    FilterKind::Notch,
    FilterKind::Peak,
    FilterKind::CombPlus,
    FilterKind::CombMinus,
    FilterKind::Formant,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterPatch {
    pub kind: FilterKind,
    /// Cutoff as a (fractional) MIDI note, so modulation adds semitones.
    pub cutoff_note: f32,
    pub reso: f32,
    /// Linear input gain.
    pub drive: f32,
    pub keytrack: f32,
    /// Filter envelope (Env 2) depth, ±1 = ±8 octaves.
    pub env: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routing {
    Serial,
    Parallel,
    /// Osc 1, sub → filter 1; osc 2, osc 3, noise → filter 2.
    Split,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LfoShape {
    Sine,
    Triangle,
    SawUp,
    SawDown,
    Square,
    SampleHold,
    Smooth,
}

const LFO_SHAPE_LIST: [LfoShape; 7] = [
    LfoShape::Sine,
    LfoShape::Triangle,
    LfoShape::SawUp,
    LfoShape::SawDown,
    LfoShape::Square,
    LfoShape::SampleHold,
    LfoShape::Smooth,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LfoPatch {
    pub shape: LfoShape,
    pub rate: f32,
    /// Cycle length in beats when tempo-synced, else 0.
    pub sync_beats: f64,
    /// Restart with each note (per-voice phase) instead of running freely.
    pub retrigger: bool,
    pub phase: f32,
    /// Fade-in time in seconds, 0 = none.
    pub fade: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModSlot {
    pub source: usize,
    pub dest: usize,
    pub amount: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceMode {
    Poly,
    Mono,
    Legato,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steal {
    Oldest,
    Quietest,
    SameNote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlideMode {
    Off,
    Always,
    Legato,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    pub osc: [OscPatch; 3],
    pub sub_wave: Wave,
    /// -12 or -24 semitones.
    pub sub_octave: f32,
    pub sub_level: f32,
    pub noise_level: f32,
    pub noise_color: f32,
    pub filter: [FilterPatch; 2],
    pub routing: Routing,
    pub env: [EnvParams; 3],
    pub amp_velocity: f32,
    pub lfo: [LfoPatch; 2],
    pub mods: [ModSlot; MOD_SLOTS],
    pub voice_count: usize,
    pub voice_mode: VoiceMode,
    pub steal: Steal,
    pub bend_range: f32,
    pub drift: f32,
    pub glide_mode: GlideMode,
    /// Seconds (per glide, or per octave when `glide_by_rate`); 0 = none.
    pub glide_time: f32,
    pub glide_by_rate: bool,
    pub out_gain: f32,
    pub out_pan: f32,
    pub soft_clip: bool,
}

impl Patch {
    /// Builds the patch from normalized parameter values.
    pub fn from_params(v: &[f32; PARAM_COUNT]) -> Self {
        let plain = |i: usize| PARAMS[i].mapping.to_plain(v[i]);
        let index = |i: usize| plain(i) as usize;
        let on = |i: usize| index(i) == 1;
        // Times at the knob's minimum mean "none".
        let time = |i: usize| {
            let t = plain(i);
            if t <= MIN_TIME * 1.001 { 0.0 } else { t }
        };

        let osc = std::array::from_fn(|o| {
            let ix = &OSC[o];
            let wave = match index(ix.wave) {
                0 => OscWave::Basic(Wave::Sine),
                1 => OscWave::Basic(Wave::Triangle),
                2 => OscWave::Basic(Wave::Saw),
                3 => OscWave::Basic(Wave::Pulse),
                _ => OscWave::Morph,
            };
            let opt = |i: usize| if i == NONE { 0.0 } else { plain(i) };
            OscPatch {
                wave,
                shape: plain(ix.shape),
                pw: plain(ix.pw),
                transpose: plain(ix.octave) * 12.0 + plain(ix.semi) + plain(ix.fine) / 100.0,
                level: plain(ix.level),
                pan: plain(ix.pan),
                reset_phase: on(ix.phase),
                unison: index(ix.unison).max(1),
                detune: plain(ix.detune),
                spread: plain(ix.spread),
                blend: plain(ix.blend),
                sync: ix.sync != NONE && on(ix.sync),
                fm: opt(ix.fm),
                ring: opt(ix.ring),
            }
        });
        let filter = std::array::from_fn(|f| {
            let ix = &FILTER[f];
            FilterPatch {
                kind: FILTER_KINDS[index(ix.kind).min(FILTER_KINDS.len() - 1)],
                cutoff_note: hz_to_note(plain(ix.cutoff)),
                reso: plain(ix.reso),
                drive: db_to_gain(plain(ix.drive)),
                keytrack: plain(ix.keytrack),
                env: plain(ix.env),
            }
        });
        let env = std::array::from_fn(|e| {
            let ix = &ENV[e];
            EnvParams {
                delay: time(ix.delay),
                attack: time(ix.attack),
                hold: time(ix.hold),
                decay: time(ix.decay),
                sustain: plain(ix.sustain),
                release: time(ix.release),
                attack_curve: plain(ix.attack_curve),
                decay_curve: plain(ix.decay_curve),
            }
        });
        let lfo = std::array::from_fn(|l| {
            let ix = &LFO[l];
            LfoPatch {
                shape: LFO_SHAPE_LIST[index(ix.shape).min(LFO_SHAPE_LIST.len() - 1)],
                rate: plain(ix.rate),
                sync_beats: LFO_SYNC_BEATS[index(ix.sync).min(LFO_SYNC_BEATS.len() - 1)],
                retrigger: on(ix.mode),
                phase: plain(ix.phase),
                fade: time(ix.fade),
            }
        });
        let mods = std::array::from_fn(|m| ModSlot {
            source: index(MODS[m].source).min(MOD_SOURCES.len() - 1),
            dest: index(MODS[m].dest).min(MOD_DESTS.len() - 1),
            amount: plain(MODS[m].amount),
        });
        Self {
            osc,
            sub_wave: match index(SUB_WAVE) {
                0 => Wave::Sine,
                1 => Wave::Triangle,
                _ => Wave::Pulse,
            },
            sub_octave: if index(SUB_OCTAVE) == 1 { -24.0 } else { -12.0 },
            sub_level: plain(SUB_LEVEL),
            noise_level: plain(NOISE_LEVEL),
            noise_color: plain(NOISE_COLOR),
            filter,
            routing: match index(ROUTING) {
                0 => Routing::Serial,
                1 => Routing::Parallel,
                _ => Routing::Split,
            },
            env,
            amp_velocity: plain(AMP_VELOCITY),
            lfo,
            mods,
            voice_count: index(VOICE_COUNT).max(1),
            voice_mode: match index(VOICE_MODE) {
                0 => VoiceMode::Poly,
                1 => VoiceMode::Mono,
                _ => VoiceMode::Legato,
            },
            steal: match index(VOICE_STEAL) {
                0 => Steal::Oldest,
                1 => Steal::Quietest,
                _ => Steal::SameNote,
            },
            bend_range: plain(BEND_RANGE),
            drift: plain(DRIFT),
            glide_mode: match index(GLIDE_MODE) {
                0 => GlideMode::Off,
                1 => GlideMode::Always,
                _ => GlideMode::Legato,
            },
            glide_time: plain(GLIDE_TIME),
            glide_by_rate: on(GLIDE_TYPE),
            out_gain: db_to_gain(plain(OUT_LEVEL)),
            out_pan: plain(OUT_PAN),
            soft_clip: on(OUT_CLIP),
        }
    }
}
