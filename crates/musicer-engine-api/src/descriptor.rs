//! Static descriptions of built-in devices and their parameters (spec §8.6.4).

#[derive(Debug)]
pub struct DeviceDescriptor {
    /// Stable identifier stored in projects, e.g. `musicer.sine`.
    pub type_id: &'static str,
    pub name: &'static str,
    pub version: u32,
    pub role: DeviceRole,
    pub params: &'static [ParamDesc],
    /// How the device panel groups the parameters. Each parameter belongs to
    /// the first group with a matching key prefix; the rest form a group of
    /// their own at the end.
    pub groups: &'static [ParamGroup],
}

impl DeviceDescriptor {
    pub fn param_index(&self, key: &str) -> Option<usize> {
        self.params.iter().position(|p| p.key == key)
    }

    /// Parameter indices per group, in display order. Empty groups are left
    /// out; ungrouped parameters come last under an empty name.
    pub fn grouped(&self) -> Vec<(&'static ParamGroup, Vec<usize>)> {
        static REST: ParamGroup = ParamGroup {
            name: "",
            prefixes: &[],
            columns: 0,
        };
        let group_of = |key: &str| {
            self.groups
                .iter()
                .position(|g| g.prefixes.iter().any(|p| key.starts_with(p)))
        };
        let mut out: Vec<(&'static ParamGroup, Vec<usize>)> = Vec::new();
        for (gi, group) in self.groups.iter().enumerate() {
            let members: Vec<usize> = (0..self.params.len())
                .filter(|&i| group_of(self.params[i].key) == Some(gi))
                .collect();
            if !members.is_empty() {
                out.push((group, members));
            }
        }
        let rest: Vec<usize> = (0..self.params.len())
            .filter(|&i| group_of(self.params[i].key).is_none())
            .collect();
        if !rest.is_empty() {
            out.push((&REST, rest));
        }
        out
    }
}

/// What a device does in a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceRole {
    /// Plays notes; a track's notes go to its first enabled instrument.
    Instrument,
    /// Processes the audio of the devices before it.
    Effect,
}

/// A titled set of parameters on the device panel.
#[derive(Debug)]
pub struct ParamGroup {
    pub name: &'static str,
    /// Key prefixes, e.g. `"osc1."`.
    pub prefixes: &'static [&'static str],
    /// Parameters per row; 0 = the panel decides.
    pub columns: u8,
}

#[derive(Debug)]
pub struct ParamDesc {
    /// Stable key stored in projects and presets. Never reuse or rename.
    pub key: &'static str,
    pub name: &'static str,
    /// Default as a plain value (seconds, dB, a choice index, ...).
    pub default: f32,
    pub mapping: ParamMapping,
    pub unit: &'static str,
}

/// Maps a normalized `0..=1` value to its plain value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamMapping {
    Linear {
        min: f32,
        max: f32,
    },
    /// Logarithmic, for frequencies and times. `min` must be positive.
    Exponential {
        min: f32,
        max: f32,
    },
    Decibels {
        min: f32,
        max: f32,
    },
    /// Whole numbers from `min` to `max`.
    Integer {
        min: i32,
        max: i32,
    },
    /// One of several named options; the plain value is the option's index.
    Choice(&'static [&'static str]),
}

impl ParamMapping {
    pub fn to_plain(self, normalized: f32) -> f32 {
        let n = normalized.clamp(0.0, 1.0);
        match self {
            ParamMapping::Linear { min, max } | ParamMapping::Decibels { min, max } => {
                min + (max - min) * n
            }
            ParamMapping::Exponential { min, max } => min * (max / min).powf(n),
            ParamMapping::Integer { min, max } => (min as f32 + (max - min) as f32 * n).round(),
            ParamMapping::Choice(options) => ((options.len().max(1) - 1) as f32 * n).round(),
        }
    }

    pub fn to_normalized(self, plain: f32) -> f32 {
        let n = match self {
            ParamMapping::Linear { min, max } | ParamMapping::Decibels { min, max } => {
                (plain - min) / (max - min)
            }
            ParamMapping::Exponential { min, max } => (plain / min).ln() / (max / min).ln(),
            ParamMapping::Integer { min, max } => {
                if max == min {
                    0.0
                } else {
                    (plain.round() - min as f32) / (max - min) as f32
                }
            }
            ParamMapping::Choice(options) => {
                if options.len() < 2 {
                    0.0
                } else {
                    plain.round() / (options.len() - 1) as f32
                }
            }
        };
        n.clamp(0.0, 1.0)
    }

    /// True for parameters that take only a few values: they jump instead
    /// of gliding and the panel shows them as lists or steppers.
    pub fn is_discrete(self) -> bool {
        matches!(self, ParamMapping::Integer { .. } | ParamMapping::Choice(_))
    }

    /// True if the range is centered on zero (pan, modulation amounts).
    pub fn is_bipolar(self) -> bool {
        match self {
            ParamMapping::Linear { min, max } => min < 0.0 && max > 0.0,
            ParamMapping::Integer { min, max } => min < 0 && max > 0,
            _ => false,
        }
    }
}

impl ParamDesc {
    /// The default as a normalized value.
    pub fn normalized_default(&self) -> f32 {
        self.mapping.to_normalized(self.default)
    }

    /// Human-readable value with unit, e.g. `"12 ms"` or `"-6.0 dB"`.
    pub fn format(&self, normalized: f32) -> String {
        let v = self.mapping.to_plain(normalized);
        if let ParamMapping::Choice(options) = self.mapping {
            return options.get(v as usize).copied().unwrap_or("?").to_owned();
        }
        if let ParamMapping::Integer { min, .. } = self.mapping {
            let sign = if min < 0 && v > 0.0 { "+" } else { "" };
            return match self.unit {
                "" => format!("{sign}{v:.0}"),
                unit => format!("{sign}{v:.0} {unit}"),
            };
        }
        match self.unit {
            "s" if v < 0.01 => format!("{:.1} ms", v * 1000.0),
            "s" if v < 1.0 => format!("{:.0} ms", v * 1000.0),
            "s" => format!("{v:.2} s"),
            "Hz" if v >= 1000.0 => format!("{:.2} kHz", v / 1000.0),
            "Hz" if v < 10.0 => format!("{v:.2} Hz"),
            "Hz" => format!("{v:.0} Hz"),
            "dB" => format!("{v:.1} dB"),
            "%" => format!("{:.0} %", v * 100.0),
            "ct" => format!("{v:+.0} ct"),
            ":1" => format!("{v:.1}:1"),
            "pan" if v.abs() < 0.005 => "C".to_owned(),
            "pan" if v < 0.0 => format!("L {:.0}", -v * 100.0),
            "pan" => format!("R {:.0}", v * 100.0),
            "" => format!("{v:.2}"),
            unit => format!("{v:.2} {unit}"),
        }
    }
}

/// Index of the parameter with `key`, evaluated at compile time so devices
/// can name their parameters by key. Fails to compile if the key is missing.
pub const fn const_param_index(params: &[ParamDesc], key: &str) -> usize {
    let mut i = 0;
    while i < params.len() {
        if str_eq(params[i].key, key) {
            return i;
        }
        i += 1;
    }
    panic!("unknown parameter key");
}

const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mappings_round_trip() {
        for m in [
            ParamMapping::Linear {
                min: -1.0,
                max: 1.0,
            },
            ParamMapping::Exponential {
                min: 0.001,
                max: 10.0,
            },
            ParamMapping::Decibels {
                min: -48.0,
                max: 6.0,
            },
        ] {
            for n in [0.0, 0.25, 0.5, 1.0] {
                assert!(
                    (m.to_normalized(m.to_plain(n)) - n).abs() < 1e-5,
                    "{m:?} {n}"
                );
            }
        }
        let e = ParamMapping::Exponential {
            min: 0.01,
            max: 1.0,
        };
        assert!((e.to_plain(0.5) - 0.1).abs() < 1e-6);
    }

    #[test]
    fn discrete_mappings() {
        let c = ParamMapping::Choice(&["A", "B", "C"]);
        assert_eq!(c.to_plain(0.0), 0.0);
        assert_eq!(c.to_plain(0.3), 1.0);
        assert_eq!(c.to_plain(1.0), 2.0);
        assert_eq!(c.to_normalized(2.0), 1.0);
        assert_eq!(c.to_plain(c.to_normalized(1.0)), 1.0);
        let i = ParamMapping::Integer { min: -3, max: 3 };
        for v in -3..=3 {
            assert_eq!(i.to_plain(i.to_normalized(v as f32)), v as f32);
        }
        assert!(i.is_discrete() && i.is_bipolar());
    }

    const PARAMS: &[ParamDesc] = &[
        ParamDesc {
            key: "a.x",
            name: "X",
            default: 2.0,
            mapping: ParamMapping::Choice(&["Off", "Low", "High"]),
            unit: "",
        },
        ParamDesc {
            key: "b.y",
            name: "Y",
            default: -0.25,
            mapping: ParamMapping::Linear {
                min: -1.0,
                max: 1.0,
            },
            unit: "pan",
        },
    ];

    #[test]
    fn lookup_defaults_and_format() {
        const Y: usize = const_param_index(PARAMS, "b.y");
        assert_eq!(Y, 1);
        assert_eq!(PARAMS[0].normalized_default(), 1.0);
        assert_eq!(PARAMS[0].format(1.0), "High");
        assert_eq!(PARAMS[1].format(PARAMS[1].normalized_default()), "L 25");
        let d = DeviceDescriptor {
            type_id: "t",
            name: "T",
            version: 1,
            role: DeviceRole::Effect,
            params: PARAMS,
            groups: &[ParamGroup {
                name: "B",
                prefixes: &["b."],
                columns: 0,
            }],
        };
        let g = d.grouped();
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].0.name, g[0].1.as_slice()), ("B", &[1][..]));
        assert_eq!((g[1].0.name, g[1].1.as_slice()), ("", &[0][..]));
    }
}
