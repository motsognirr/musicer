//! Time signatures and bar/beat positions.

use crate::{MusicalTime, TICKS_PER_BEAT};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TimeSignature {
    pub numerator: u8,
    /// A power of two: 1, 2, 4, 8, 16 or 32.
    pub denominator: u8,
}

impl TimeSignature {
    pub const FOUR_FOUR: Self = Self {
        numerator: 4,
        denominator: 4,
    };

    pub fn is_valid(self) -> bool {
        self.numerator >= 1 && matches!(self.denominator, 1 | 2 | 4 | 8 | 16 | 32)
    }

    /// Length of one beat (one `1/denominator` note).
    pub fn beat_length(self) -> MusicalTime {
        MusicalTime(4 * TICKS_PER_BEAT / self.denominator as i64)
    }

    pub fn bar_length(self) -> MusicalTime {
        MusicalTime(self.beat_length().0 * self.numerator as i64)
    }
}

/// A time signature that starts at bar `bar` (0-based).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TimeSignaturePoint {
    pub bar: i64,
    pub signature: TimeSignature,
}

/// A position as bar, beat (both 1-based) and ticks at 960 per beat, for display.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BarBeatTick {
    pub bar: i64,
    pub beat: i64,
    pub tick: i64,
}

impl std::fmt::Display for BarBeatTick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{:03}", self.bar, self.beat, self.tick)
    }
}

/// Time signature changes. Changes happen at bar lines.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(try_from = "Vec<TimeSignaturePoint>", into = "Vec<TimeSignaturePoint>")]
pub struct TimeSignatureMap {
    points: Vec<TimeSignaturePoint>,
    /// Musical start of each point.
    starts: Vec<MusicalTime>,
}

impl TryFrom<Vec<TimeSignaturePoint>> for TimeSignatureMap {
    type Error = String;
    fn try_from(points: Vec<TimeSignaturePoint>) -> Result<Self, String> {
        Self::new(points)
    }
}

impl From<TimeSignatureMap> for Vec<TimeSignaturePoint> {
    fn from(m: TimeSignatureMap) -> Self {
        m.points
    }
}

impl TimeSignatureMap {
    pub fn constant(signature: TimeSignature) -> Self {
        Self::new(vec![TimeSignaturePoint { bar: 0, signature }]).expect("valid constant map")
    }

    pub fn new(points: Vec<TimeSignaturePoint>) -> Result<Self, String> {
        match points.first() {
            None => return Err("a time signature map needs at least one point".into()),
            Some(p) if p.bar != 0 => return Err("the first time signature must be at bar 0".into()),
            _ => {}
        }
        if points.windows(2).any(|w| w[1].bar <= w[0].bar) {
            return Err("time signature changes must be in increasing bar order".into());
        }
        if let Some(p) = points.iter().find(|p| !p.signature.is_valid()) {
            return Err(format!(
                "invalid time signature {}/{}",
                p.signature.numerator, p.signature.denominator
            ));
        }
        let mut starts = Vec::with_capacity(points.len());
        let mut at = MusicalTime::ZERO;
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                let prev = points[i - 1];
                at += MusicalTime(prev.signature.bar_length().0 * (p.bar - prev.bar));
            }
            starts.push(at);
        }
        Ok(Self { points, starts })
    }

    pub fn points(&self) -> &[TimeSignaturePoint] {
        &self.points
    }

    fn index_at(&self, t: MusicalTime) -> usize {
        match self.starts.binary_search(&t) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        }
    }

    pub fn signature_at(&self, t: MusicalTime) -> TimeSignature {
        self.points[self.index_at(t)].signature
    }

    /// Musical start of 0-based bar `bar`.
    pub fn bar_start(&self, bar: i64) -> MusicalTime {
        let i = match self.points.binary_search_by(|p| p.bar.cmp(&bar)) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        };
        let p = self.points[i];
        self.starts[i] + MusicalTime(p.signature.bar_length().0 * (bar - p.bar))
    }

    pub fn bar_beat_tick(&self, t: MusicalTime) -> BarBeatTick {
        let i = self.index_at(t);
        let p = self.points[i];
        let rel = t - self.starts[i];
        let bar_len = p.signature.bar_length().0;
        let beat_len = p.signature.beat_length().0;
        let bar = p.bar + rel.0.div_euclid(bar_len);
        let in_bar = rel.0.rem_euclid(bar_len);
        BarBeatTick {
            bar: bar + 1,
            beat: in_bar / beat_len + 1,
            tick: (in_bar % beat_len) * 960 / beat_len,
        }
    }

    /// The first beat at or after `t`, and whether it is the first beat of a bar.
    pub fn next_beat(&self, t: MusicalTime) -> (MusicalTime, bool) {
        let i = self.index_at(t);
        let p = self.points[i];
        let beat_len = p.signature.beat_length().0;
        let bar_len = p.signature.bar_length().0;
        let rel = (t - self.starts[i]).0;
        let k = rel.div_euclid(beat_len) + i64::from(rel.rem_euclid(beat_len) != 0);
        let beat = self.starts[i] + MusicalTime(k * beat_len);
        // A signature change may start before that beat.
        if let Some(&next_start) = self.starts.get(i + 1)
            && beat >= next_start
        {
            return (next_start, true);
        }
        let downbeat = (beat - self.starts[i]).0.rem_euclid(bar_len) == 0;
        (beat, downbeat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_beat_tick_in_four_four() {
        let m = TimeSignatureMap::constant(TimeSignature::FOUR_FOUR);
        let bbt = m.bar_beat_tick(MusicalTime::beats(5) + MusicalTime::fraction(1, 16));
        assert_eq!(
            bbt,
            BarBeatTick {
                bar: 2,
                beat: 2,
                tick: 240
            }
        );
        assert_eq!(bbt.to_string(), "2.2.240");
        assert_eq!(m.bar_start(3), MusicalTime::beats(12));
    }

    #[test]
    fn signature_changes() {
        let m = TimeSignatureMap::new(vec![
            TimeSignaturePoint {
                bar: 0,
                signature: TimeSignature::FOUR_FOUR,
            },
            TimeSignaturePoint {
                bar: 2,
                signature: TimeSignature {
                    numerator: 6,
                    denominator: 8,
                },
            },
        ])
        .unwrap();
        assert_eq!(m.bar_start(2), MusicalTime::beats(8));
        // 6/8 bar = 3 quarter notes.
        assert_eq!(m.bar_start(3), MusicalTime::beats(11));
        let bbt = m.bar_beat_tick(MusicalTime::beats(8) + MusicalTime::fraction(1, 8));
        assert_eq!((bbt.bar, bbt.beat, bbt.tick), (3, 2, 0));
    }

    #[test]
    fn next_beat_and_downbeats() {
        let m = TimeSignatureMap::constant(TimeSignature {
            numerator: 3,
            denominator: 4,
        });
        assert_eq!(m.next_beat(MusicalTime::ZERO), (MusicalTime::ZERO, true));
        assert_eq!(m.next_beat(MusicalTime(1)), (MusicalTime::beats(1), false));
        assert_eq!(
            m.next_beat(MusicalTime::beats(3)),
            (MusicalTime::beats(3), true)
        );
    }

    #[test]
    fn invalid_maps_are_rejected() {
        assert!(TimeSignatureMap::new(vec![]).is_err());
        assert!(
            TimeSignatureMap::new(vec![TimeSignaturePoint {
                bar: 0,
                signature: TimeSignature {
                    numerator: 4,
                    denominator: 3
                }
            }])
            .is_err()
        );
    }
}
