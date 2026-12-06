//! Parameters of the "Analog" synth. Generated once by a script and
//! maintained by hand since: keys are stored in projects and presets, so
//! never rename or reuse one. New parameters go at the end of their group.

use musicer_engine_api::{
    DeviceDescriptor, DeviceRole, ParamDesc, ParamGroup, ParamMapping as M, const_param_index,
};

pub const TYPE_ID: &str = "musicer.analog";

pub const WAVES: &[&str] = &["Sine", "Triangle", "Saw", "Pulse", "Morph"];
pub const PHASES: &[&str] = &["Free", "Reset"];
pub const OFF_ON: &[&str] = &["Off", "On"];
pub const SUB_WAVES: &[&str] = &["Sine", "Triangle", "Square"];
pub const SUB_OCTAVES: &[&str] = &["-1", "-2"];
pub const FILTER_TYPES: &[&str] = &[
    "Off",
    "Ladder 24",
    "Ladder 12",
    "Low-pass",
    "High-pass",
    "Band-pass",
    "Notch",
    "Peak",
    "Comb +",
    "Comb −",
    "Formant",
];
pub const ROUTINGS: &[&str] = &["Serial", "Parallel", "Split"];
pub const LFO_SHAPES: &[&str] = &[
    "Sine",
    "Triangle",
    "Saw up",
    "Saw down",
    "Square",
    "Sample & hold",
    "Smooth random",
];
pub const LFO_SYNC: &[&str] = &[
    "Off", "4/1", "2/1", "1/1", "1/2", "1/4.", "1/4", "1/4T", "1/8.", "1/8", "1/8T", "1/16",
    "1/16T", "1/32",
];
/// Length of one cycle in beats for each [`LFO_SYNC`] entry (0 = free).
pub const LFO_SYNC_BEATS: [f64; 14] = [
    0.0,
    16.0,
    8.0,
    4.0,
    2.0,
    1.5,
    1.0,
    2.0 / 3.0,
    0.75,
    0.5,
    1.0 / 3.0,
    0.25,
    1.0 / 6.0,
    0.125,
];
pub const LFO_MODES: &[&str] = &["Free", "Note"];
pub const MOD_SOURCES: &[&str] = &[
    "Off",
    "Env 2",
    "Env 3",
    "LFO 1",
    "LFO 2",
    "Velocity",
    "Key",
    "Mod wheel",
    "Aftertouch",
    "Random",
];
pub const MOD_DESTS: &[&str] = &[
    "Off",
    "Pitch",
    "Osc 1 pitch",
    "Osc 2 pitch",
    "Osc 3 pitch",
    "Osc 1 level",
    "Osc 2 level",
    "Osc 3 level",
    "Shape",
    "Width",
    "FM",
    "Detune",
    "Sub level",
    "Noise level",
    "Filter 1 cutoff",
    "Filter 1 reso",
    "Filter 2 cutoff",
    "Filter 2 reso",
    "Amp",
    "Pan",
    "LFO 1 rate",
    "LFO 2 rate",
];
pub const VOICE_MODES: &[&str] = &["Poly", "Mono", "Legato"];
pub const STEAL_MODES: &[&str] = &["Oldest", "Quietest", "Same note"];
pub const GLIDE_MODES: &[&str] = &["Off", "Always", "Legato"];
pub const GLIDE_TYPES: &[&str] = &["Time", "Rate"];

const UNIT: M = M::Linear { min: 0.0, max: 1.0 };
const BIPOLAR: M = M::Linear {
    min: -1.0,
    max: 1.0,
};
/// Shortest envelope or fade time; the knob's lowest position means "none".
pub const MIN_TIME: f32 = 0.0005;
const TIME: M = M::Exponential {
    min: MIN_TIME,
    max: 20.0,
};

const fn p(
    key: &'static str,
    name: &'static str,
    default: f32,
    mapping: M,
    unit: &'static str,
) -> ParamDesc {
    ParamDesc {
        key,
        name,
        default,
        mapping,
        unit,
    }
}

pub const PARAMS: &[ParamDesc] = &[
    p("osc1.wave", "Wave", 2.0, M::Choice(WAVES), ""),
    p("osc1.shape", "Shape", 0.5, UNIT, "%"),
    p(
        "osc1.pw",
        "Width",
        0.5,
        M::Linear {
            min: 0.05,
            max: 0.95,
        },
        "%",
    ),
    p(
        "osc1.octave",
        "Octave",
        0.0,
        M::Integer { min: -3, max: 3 },
        "",
    ),
    p(
        "osc1.semi",
        "Semi",
        0.0,
        M::Integer { min: -12, max: 12 },
        "st",
    ),
    p(
        "osc1.fine",
        "Fine",
        0.0,
        M::Linear {
            min: -100.0,
            max: 100.0,
        },
        "ct",
    ),
    p("osc1.level", "Level", 0.8, UNIT, "%"),
    p("osc1.pan", "Pan", 0.0, BIPOLAR, "pan"),
    p("osc1.phase", "Phase", 0.0, M::Choice(PHASES), ""),
    p(
        "osc1.unison",
        "Unison",
        1.0,
        M::Integer { min: 1, max: 16 },
        "",
    ),
    p("osc1.detune", "Detune", 0.25, UNIT, "%"),
    p("osc1.spread", "Spread", 0.5, UNIT, "%"),
    p("osc1.blend", "Blend", 0.75, UNIT, "%"),
    p("osc2.wave", "Wave", 2.0, M::Choice(WAVES), ""),
    p("osc2.shape", "Shape", 0.5, UNIT, "%"),
    p(
        "osc2.pw",
        "Width",
        0.5,
        M::Linear {
            min: 0.05,
            max: 0.95,
        },
        "%",
    ),
    p(
        "osc2.octave",
        "Octave",
        0.0,
        M::Integer { min: -3, max: 3 },
        "",
    ),
    p(
        "osc2.semi",
        "Semi",
        0.0,
        M::Integer { min: -12, max: 12 },
        "st",
    ),
    p(
        "osc2.fine",
        "Fine",
        7.0,
        M::Linear {
            min: -100.0,
            max: 100.0,
        },
        "ct",
    ),
    p("osc2.level", "Level", 0.6, UNIT, "%"),
    p("osc2.pan", "Pan", 0.0, BIPOLAR, "pan"),
    p("osc2.phase", "Phase", 0.0, M::Choice(PHASES), ""),
    p(
        "osc2.unison",
        "Unison",
        1.0,
        M::Integer { min: 1, max: 16 },
        "",
    ),
    p("osc2.detune", "Detune", 0.25, UNIT, "%"),
    p("osc2.spread", "Spread", 0.5, UNIT, "%"),
    p("osc2.blend", "Blend", 0.75, UNIT, "%"),
    p("osc2.sync", "Sync", 0.0, M::Choice(OFF_ON), ""),
    p("osc2.fm", "FM", 0.0, UNIT, "%"),
    p("osc2.ring", "Ring", 0.0, UNIT, "%"),
    p("osc3.wave", "Wave", 3.0, M::Choice(WAVES), ""),
    p("osc3.shape", "Shape", 0.5, UNIT, "%"),
    p(
        "osc3.pw",
        "Width",
        0.5,
        M::Linear {
            min: 0.05,
            max: 0.95,
        },
        "%",
    ),
    p(
        "osc3.octave",
        "Octave",
        -1.0,
        M::Integer { min: -3, max: 3 },
        "",
    ),
    p(
        "osc3.semi",
        "Semi",
        0.0,
        M::Integer { min: -12, max: 12 },
        "st",
    ),
    p(
        "osc3.fine",
        "Fine",
        0.0,
        M::Linear {
            min: -100.0,
            max: 100.0,
        },
        "ct",
    ),
    p("osc3.level", "Level", 0.0, UNIT, "%"),
    p("osc3.pan", "Pan", 0.0, BIPOLAR, "pan"),
    p("osc3.phase", "Phase", 0.0, M::Choice(PHASES), ""),
    p(
        "osc3.unison",
        "Unison",
        1.0,
        M::Integer { min: 1, max: 16 },
        "",
    ),
    p("osc3.detune", "Detune", 0.25, UNIT, "%"),
    p("osc3.spread", "Spread", 0.5, UNIT, "%"),
    p("osc3.blend", "Blend", 0.75, UNIT, "%"),
    p("osc3.sync", "Sync", 0.0, M::Choice(OFF_ON), ""),
    p("osc3.fm", "FM", 0.0, UNIT, "%"),
    p("osc3.ring", "Ring", 0.0, UNIT, "%"),
    p("sub.wave", "Wave", 0.0, M::Choice(SUB_WAVES), ""),
    p("sub.octave", "Octave", 0.0, M::Choice(SUB_OCTAVES), ""),
    p("sub.level", "Sub", 0.3, UNIT, "%"),
    p("noise.level", "Noise", 0.0, UNIT, "%"),
    p("noise.color", "Color", 1.0, UNIT, "%"),
    p("filter1.type", "Type", 1.0, M::Choice(FILTER_TYPES), ""),
    p(
        "filter1.cutoff",
        "Cutoff",
        1800.0,
        M::Exponential {
            min: 20.0,
            max: 20_000.0,
        },
        "Hz",
    ),
    p("filter1.reso", "Resonance", 0.15, UNIT, "%"),
    p(
        "filter1.drive",
        "Drive",
        0.0,
        M::Decibels {
            min: 0.0,
            max: 24.0,
        },
        "dB",
    ),
    p("filter1.keytrack", "Key track", 0.5, UNIT, "%"),
    p("filter1.env", "Env amount", 0.3, BIPOLAR, "%"),
    p("filter2.type", "Type", 0.0, M::Choice(FILTER_TYPES), ""),
    p(
        "filter2.cutoff",
        "Cutoff",
        800.0,
        M::Exponential {
            min: 20.0,
            max: 20_000.0,
        },
        "Hz",
    ),
    p("filter2.reso", "Resonance", 0.0, UNIT, "%"),
    p(
        "filter2.drive",
        "Drive",
        0.0,
        M::Decibels {
            min: 0.0,
            max: 24.0,
        },
        "dB",
    ),
    p("filter2.keytrack", "Key track", 0.0, UNIT, "%"),
    p("filter2.env", "Env amount", 0.0, BIPOLAR, "%"),
    p("filter.routing", "Routing", 0.0, M::Choice(ROUTINGS), ""),
    p("env1.delay", "Delay", MIN_TIME, TIME, "s"),
    p("env1.attack", "Attack", 0.004, TIME, "s"),
    p("env1.hold", "Hold", MIN_TIME, TIME, "s"),
    p("env1.decay", "Decay", 0.6, TIME, "s"),
    p("env1.sustain", "Sustain", 0.7, UNIT, "%"),
    p("env1.release", "Release", 0.35, TIME, "s"),
    p("env1.attack_curve", "A curve", 0.0, BIPOLAR, "%"),
    p("env1.decay_curve", "D/R curve", 0.5, BIPOLAR, "%"),
    p("amp.velocity", "Velocity", 0.6, UNIT, "%"),
    p("env2.delay", "Delay", MIN_TIME, TIME, "s"),
    p("env2.attack", "Attack", 0.002, TIME, "s"),
    p("env2.hold", "Hold", MIN_TIME, TIME, "s"),
    p("env2.decay", "Decay", 0.45, TIME, "s"),
    p("env2.sustain", "Sustain", 0.25, UNIT, "%"),
    p("env2.release", "Release", 0.35, TIME, "s"),
    p("env2.attack_curve", "A curve", 0.0, BIPOLAR, "%"),
    p("env2.decay_curve", "D/R curve", 0.5, BIPOLAR, "%"),
    p("env3.delay", "Delay", MIN_TIME, TIME, "s"),
    p("env3.attack", "Attack", 0.01, TIME, "s"),
    p("env3.hold", "Hold", MIN_TIME, TIME, "s"),
    p("env3.decay", "Decay", 0.5, TIME, "s"),
    p("env3.sustain", "Sustain", 0.0, UNIT, "%"),
    p("env3.release", "Release", 0.5, TIME, "s"),
    p("env3.attack_curve", "A curve", 0.0, BIPOLAR, "%"),
    p("env3.decay_curve", "D/R curve", 0.5, BIPOLAR, "%"),
    p("lfo1.shape", "Shape", 0.0, M::Choice(LFO_SHAPES), ""),
    p(
        "lfo1.rate",
        "Rate",
        5.0,
        M::Exponential {
            min: 0.02,
            max: 40.0,
        },
        "Hz",
    ),
    p("lfo1.sync", "Sync", 0.0, M::Choice(LFO_SYNC), ""),
    p("lfo1.mode", "Retrigger", 0.0, M::Choice(LFO_MODES), ""),
    p("lfo1.phase", "Phase", 0.0, UNIT, "%"),
    p("lfo1.fade", "Fade in", MIN_TIME, TIME, "s"),
    p("lfo2.shape", "Shape", 0.0, M::Choice(LFO_SHAPES), ""),
    p(
        "lfo2.rate",
        "Rate",
        0.5,
        M::Exponential {
            min: 0.02,
            max: 40.0,
        },
        "Hz",
    ),
    p("lfo2.sync", "Sync", 0.0, M::Choice(LFO_SYNC), ""),
    p("lfo2.mode", "Retrigger", 0.0, M::Choice(LFO_MODES), ""),
    p("lfo2.phase", "Phase", 0.0, UNIT, "%"),
    p("lfo2.fade", "Fade in", MIN_TIME, TIME, "s"),
    p("mod1.source", "Source", 3.0, M::Choice(MOD_SOURCES), ""),
    p("mod1.dest", "Destination", 1.0, M::Choice(MOD_DESTS), ""),
    p("mod1.amount", "Amount", 0.0, BIPOLAR, "%"),
    p("mod2.source", "Source", 5.0, M::Choice(MOD_SOURCES), ""),
    p("mod2.dest", "Destination", 14.0, M::Choice(MOD_DESTS), ""),
    p("mod2.amount", "Amount", 0.15, BIPOLAR, "%"),
    p("mod3.source", "Source", 0.0, M::Choice(MOD_SOURCES), ""),
    p("mod3.dest", "Destination", 0.0, M::Choice(MOD_DESTS), ""),
    p("mod3.amount", "Amount", 0.0, BIPOLAR, "%"),
    p("mod4.source", "Source", 0.0, M::Choice(MOD_SOURCES), ""),
    p("mod4.dest", "Destination", 0.0, M::Choice(MOD_DESTS), ""),
    p("mod4.amount", "Amount", 0.0, BIPOLAR, "%"),
    p("mod5.source", "Source", 0.0, M::Choice(MOD_SOURCES), ""),
    p("mod5.dest", "Destination", 0.0, M::Choice(MOD_DESTS), ""),
    p("mod5.amount", "Amount", 0.0, BIPOLAR, "%"),
    p("mod6.source", "Source", 0.0, M::Choice(MOD_SOURCES), ""),
    p("mod6.dest", "Destination", 0.0, M::Choice(MOD_DESTS), ""),
    p("mod6.amount", "Amount", 0.0, BIPOLAR, "%"),
    p("mod7.source", "Source", 0.0, M::Choice(MOD_SOURCES), ""),
    p("mod7.dest", "Destination", 0.0, M::Choice(MOD_DESTS), ""),
    p("mod7.amount", "Amount", 0.0, BIPOLAR, "%"),
    p("mod8.source", "Source", 0.0, M::Choice(MOD_SOURCES), ""),
    p("mod8.dest", "Destination", 0.0, M::Choice(MOD_DESTS), ""),
    p("mod8.amount", "Amount", 0.0, BIPOLAR, "%"),
    p(
        "voice.count",
        "Voices",
        16.0,
        M::Integer { min: 1, max: 32 },
        "",
    ),
    p("voice.mode", "Mode", 0.0, M::Choice(VOICE_MODES), ""),
    p("voice.steal", "Steal", 0.0, M::Choice(STEAL_MODES), ""),
    p(
        "voice.bend",
        "Bend range",
        2.0,
        M::Integer { min: 0, max: 24 },
        "st",
    ),
    p("voice.drift", "Drift", 0.2, UNIT, "%"),
    p("glide.mode", "Glide", 0.0, M::Choice(GLIDE_MODES), ""),
    p(
        "glide.time",
        "Glide time",
        0.08,
        M::Exponential {
            min: 0.001,
            max: 5.0,
        },
        "s",
    ),
    p("glide.type", "Glide by", 0.0, M::Choice(GLIDE_TYPES), ""),
    p(
        "out.level",
        "Level",
        0.0,
        M::Decibels {
            min: -48.0,
            max: 12.0,
        },
        "dB",
    ),
    p("out.pan", "Pan", 0.0, BIPOLAR, "pan"),
    p("out.clip", "Soft clip", 1.0, M::Choice(OFF_ON), ""),
];

pub static DESCRIPTOR: DeviceDescriptor = DeviceDescriptor {
    type_id: TYPE_ID,
    name: "Analog",
    version: 1,
    role: DeviceRole::Instrument,
    params: PARAMS,
    groups: &[
        ParamGroup {
            name: "Osc 1",
            prefixes: &["osc1."],
            columns: 7,
        },
        ParamGroup {
            name: "Osc 2",
            prefixes: &["osc2."],
            columns: 8,
        },
        ParamGroup {
            name: "Osc 3",
            prefixes: &["osc3."],
            columns: 8,
        },
        ParamGroup {
            name: "Sub & noise",
            prefixes: &["sub.", "noise."],
            columns: 3,
        },
        ParamGroup {
            name: "Filter 1",
            prefixes: &["filter1."],
            columns: 3,
        },
        ParamGroup {
            name: "Filter 2",
            prefixes: &["filter2.", "filter."],
            columns: 4,
        },
        ParamGroup {
            name: "Amp envelope",
            prefixes: &["env1.", "amp."],
            columns: 5,
        },
        ParamGroup {
            name: "Filter envelope (Env 2)",
            prefixes: &["env2."],
            columns: 4,
        },
        ParamGroup {
            name: "Mod envelope (Env 3)",
            prefixes: &["env3."],
            columns: 4,
        },
        ParamGroup {
            name: "LFO 1",
            prefixes: &["lfo1."],
            columns: 3,
        },
        ParamGroup {
            name: "LFO 2",
            prefixes: &["lfo2."],
            columns: 3,
        },
        ParamGroup {
            name: "Mod matrix",
            prefixes: &["mod"],
            columns: 6,
        },
        ParamGroup {
            name: "Voice",
            prefixes: &["voice.", "glide."],
            columns: 4,
        },
        ParamGroup {
            name: "Output",
            prefixes: &["out."],
            columns: 3,
        },
    ],
};

const fn i(key: &str) -> usize {
    const_param_index(PARAMS, key)
}

/// Marks a parameter an oscillator doesn't have (osc 1 has no sync, FM or ring).
pub const NONE: usize = usize::MAX;

pub struct OscIdx {
    pub wave: usize,
    pub shape: usize,
    pub pw: usize,
    pub octave: usize,
    pub semi: usize,
    pub fine: usize,
    pub level: usize,
    pub pan: usize,
    pub phase: usize,
    pub unison: usize,
    pub detune: usize,
    pub spread: usize,
    pub blend: usize,
    pub sync: usize,
    pub fm: usize,
    pub ring: usize,
}

macro_rules! osc_idx {
    ($n:literal, $sync:expr, $fm:expr, $ring:expr) => {
        OscIdx {
            wave: i(concat!("osc", $n, ".wave")),
            shape: i(concat!("osc", $n, ".shape")),
            pw: i(concat!("osc", $n, ".pw")),
            octave: i(concat!("osc", $n, ".octave")),
            semi: i(concat!("osc", $n, ".semi")),
            fine: i(concat!("osc", $n, ".fine")),
            level: i(concat!("osc", $n, ".level")),
            pan: i(concat!("osc", $n, ".pan")),
            phase: i(concat!("osc", $n, ".phase")),
            unison: i(concat!("osc", $n, ".unison")),
            detune: i(concat!("osc", $n, ".detune")),
            spread: i(concat!("osc", $n, ".spread")),
            blend: i(concat!("osc", $n, ".blend")),
            sync: $sync,
            fm: $fm,
            ring: $ring,
        }
    };
}

pub const OSC: [OscIdx; 3] = [
    osc_idx!(1, NONE, NONE, NONE),
    osc_idx!(2, i("osc2.sync"), i("osc2.fm"), i("osc2.ring")),
    osc_idx!(3, i("osc3.sync"), i("osc3.fm"), i("osc3.ring")),
];

pub const SUB_WAVE: usize = i("sub.wave");
pub const SUB_OCTAVE: usize = i("sub.octave");
pub const SUB_LEVEL: usize = i("sub.level");
pub const NOISE_LEVEL: usize = i("noise.level");
pub const NOISE_COLOR: usize = i("noise.color");

pub struct FilterIdx {
    pub kind: usize,
    pub cutoff: usize,
    pub reso: usize,
    pub drive: usize,
    pub keytrack: usize,
    pub env: usize,
}

macro_rules! filter_idx {
    ($n:literal) => {
        FilterIdx {
            kind: i(concat!("filter", $n, ".type")),
            cutoff: i(concat!("filter", $n, ".cutoff")),
            reso: i(concat!("filter", $n, ".reso")),
            drive: i(concat!("filter", $n, ".drive")),
            keytrack: i(concat!("filter", $n, ".keytrack")),
            env: i(concat!("filter", $n, ".env")),
        }
    };
}

pub const FILTER: [FilterIdx; 2] = [filter_idx!(1), filter_idx!(2)];
pub const ROUTING: usize = i("filter.routing");

pub struct EnvIdx {
    pub delay: usize,
    pub attack: usize,
    pub hold: usize,
    pub decay: usize,
    pub sustain: usize,
    pub release: usize,
    pub attack_curve: usize,
    pub decay_curve: usize,
}

macro_rules! env_idx {
    ($n:literal) => {
        EnvIdx {
            delay: i(concat!("env", $n, ".delay")),
            attack: i(concat!("env", $n, ".attack")),
            hold: i(concat!("env", $n, ".hold")),
            decay: i(concat!("env", $n, ".decay")),
            sustain: i(concat!("env", $n, ".sustain")),
            release: i(concat!("env", $n, ".release")),
            attack_curve: i(concat!("env", $n, ".attack_curve")),
            decay_curve: i(concat!("env", $n, ".decay_curve")),
        }
    };
}

pub const ENV: [EnvIdx; 3] = [env_idx!(1), env_idx!(2), env_idx!(3)];
pub const AMP_VELOCITY: usize = i("amp.velocity");

pub struct LfoIdx {
    pub shape: usize,
    pub rate: usize,
    pub sync: usize,
    pub mode: usize,
    pub phase: usize,
    pub fade: usize,
}

macro_rules! lfo_idx {
    ($n:literal) => {
        LfoIdx {
            shape: i(concat!("lfo", $n, ".shape")),
            rate: i(concat!("lfo", $n, ".rate")),
            sync: i(concat!("lfo", $n, ".sync")),
            mode: i(concat!("lfo", $n, ".mode")),
            phase: i(concat!("lfo", $n, ".phase")),
            fade: i(concat!("lfo", $n, ".fade")),
        }
    };
}

pub const LFO: [LfoIdx; 2] = [lfo_idx!(1), lfo_idx!(2)];

pub struct ModIdx {
    pub source: usize,
    pub dest: usize,
    pub amount: usize,
}

macro_rules! mod_idx {
    ($n:literal) => {
        ModIdx {
            source: i(concat!("mod", $n, ".source")),
            dest: i(concat!("mod", $n, ".dest")),
            amount: i(concat!("mod", $n, ".amount")),
        }
    };
}

pub const MOD_SLOTS: usize = 8;
pub const MODS: [ModIdx; MOD_SLOTS] = [
    mod_idx!(1),
    mod_idx!(2),
    mod_idx!(3),
    mod_idx!(4),
    mod_idx!(5),
    mod_idx!(6),
    mod_idx!(7),
    mod_idx!(8),
];

pub const VOICE_COUNT: usize = i("voice.count");
pub const VOICE_MODE: usize = i("voice.mode");
pub const VOICE_STEAL: usize = i("voice.steal");
pub const BEND_RANGE: usize = i("voice.bend");
pub const DRIFT: usize = i("voice.drift");
pub const GLIDE_MODE: usize = i("glide.mode");
pub const GLIDE_TIME: usize = i("glide.time");
pub const GLIDE_TYPE: usize = i("glide.type");
pub const OUT_LEVEL: usize = i("out.level");
pub const OUT_PAN: usize = i("out.pan");
pub const OUT_CLIP: usize = i("out.clip");
pub const PARAM_COUNT: usize = PARAMS.len();
