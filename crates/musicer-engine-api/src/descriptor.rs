//! Static descriptions of built-in devices and their parameters (spec §8.6.4).

#[derive(Debug)]
pub struct DeviceDescriptor {
    /// Stable identifier stored in projects, e.g. `musicer.sine`.
    pub type_id: &'static str,
    pub name: &'static str,
    pub version: u32,
    pub params: &'static [ParamDesc],
}

impl DeviceDescriptor {
    pub fn param_index(&self, key: &str) -> Option<usize> {
        self.params.iter().position(|p| p.key == key)
    }
}

#[derive(Debug)]
pub struct ParamDesc {
    /// Stable key stored in projects and presets. Never reuse or rename.
    pub key: &'static str,
    pub name: &'static str,
    /// Normalized default.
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
}

impl ParamMapping {
    pub fn to_plain(self, normalized: f32) -> f32 {
        let n = normalized.clamp(0.0, 1.0);
        match self {
            ParamMapping::Linear { min, max } | ParamMapping::Decibels { min, max } => {
                min + (max - min) * n
            }
            ParamMapping::Exponential { min, max } => min * (max / min).powf(n),
        }
    }

    pub fn to_normalized(self, plain: f32) -> f32 {
        let n = match self {
            ParamMapping::Linear { min, max } | ParamMapping::Decibels { min, max } => {
                (plain - min) / (max - min)
            }
            ParamMapping::Exponential { min, max } => (plain / min).ln() / (max / min).ln(),
        };
        n.clamp(0.0, 1.0)
    }
}

impl ParamDesc {
    /// Human-readable value with unit, e.g. `"12 ms"` or `"-6.0 dB"`.
    pub fn format(&self, normalized: f32) -> String {
        let v = self.mapping.to_plain(normalized);
        match self.unit {
            "s" if v < 1.0 => format!("{:.0} ms", v * 1000.0),
            "s" => format!("{v:.2} s"),
            "dB" => format!("{v:.1} dB"),
            "%" => format!("{:.0} %", v * 100.0),
            "" => format!("{v:.2}"),
            unit => format!("{v:.2} {unit}"),
        }
    }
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
}
