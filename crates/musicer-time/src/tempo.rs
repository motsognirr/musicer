//! Tempo map: musical time ↔ seconds, with constant and linearly ramped segments.
//!
//! A ramp interpolates BPM linearly *in beats* between two points:
//! `bpm(x) = b0 + k·x` for `x` beats into the segment. Elapsed seconds are
//! the closed-form integral `60/k · ln(bpm(x)/b0)`, and its inverse is
//! `x(s) = b0·(exp(k·s/60) − 1)/k`, so conversions never accumulate error.

use crate::{MusicalTime, SampleTime, TICKS_PER_BEAT};
use serde::{Deserialize, Serialize};

pub const MIN_BPM: f64 = 20.0;
pub const MAX_BPM: f64 = 999.0;

/// A tempo change at `at`. If `ramp` is set, the tempo moves linearly
/// (in beats) from `bpm` to the next point's `bpm`; otherwise it holds.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct TempoPoint {
    pub at: MusicalTime,
    pub bpm: f64,
    #[serde(default)]
    pub ramp: bool,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum TempoError {
    #[error("a tempo map needs at least one point")]
    Empty,
    #[error("the first tempo point must be at position zero")]
    FirstNotAtZero,
    #[error("tempo points must be in strictly increasing order")]
    NotIncreasing,
    #[error("tempo {0} BPM is outside {MIN_BPM}–{MAX_BPM}")]
    OutOfRange(f64),
}

/// A validated tempo map with cached segment start times.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(try_from = "TempoMapData", into = "TempoMapData")]
pub struct TempoMap {
    points: Vec<TempoPoint>,
    /// Seconds at each point's position.
    seconds: Vec<f64>,
}

#[derive(Serialize, Deserialize)]
struct TempoMapData {
    points: Vec<TempoPoint>,
}

impl TryFrom<TempoMapData> for TempoMap {
    type Error = TempoError;
    fn try_from(d: TempoMapData) -> Result<Self, TempoError> {
        TempoMap::new(d.points)
    }
}

impl From<TempoMap> for TempoMapData {
    fn from(m: TempoMap) -> Self {
        TempoMapData { points: m.points }
    }
}

impl PartialEq for TempoMap {
    fn eq(&self, other: &Self) -> bool {
        self.points == other.points
    }
}

impl TempoMap {
    pub fn constant(bpm: f64) -> Result<Self, TempoError> {
        Self::new(vec![TempoPoint {
            at: MusicalTime::ZERO,
            bpm,
            ramp: false,
        }])
    }

    pub fn new(points: Vec<TempoPoint>) -> Result<Self, TempoError> {
        let first = points.first().ok_or(TempoError::Empty)?;
        if first.at != MusicalTime::ZERO {
            return Err(TempoError::FirstNotAtZero);
        }
        for p in &points {
            if !(MIN_BPM..=MAX_BPM).contains(&p.bpm) || !p.bpm.is_finite() {
                return Err(TempoError::OutOfRange(p.bpm));
            }
        }
        if points.windows(2).any(|w| w[1].at <= w[0].at) {
            return Err(TempoError::NotIncreasing);
        }
        let mut seconds = Vec::with_capacity(points.len());
        let mut acc = 0.0;
        for i in 0..points.len() {
            seconds.push(acc);
            if i + 1 < points.len() {
                let beats = (points[i + 1].at - points[i].at).as_beats_f64();
                acc += Self::segment_seconds(&points, i, beats);
            }
        }
        Ok(Self { points, seconds })
    }

    pub fn points(&self) -> &[TempoPoint] {
        &self.points
    }

    /// Start and end BPM of segment `i` (end equals start unless ramped).
    fn segment_bpms(points: &[TempoPoint], i: usize) -> (f64, f64) {
        let p = points[i];
        match points.get(i + 1) {
            Some(next) if p.ramp => (p.bpm, next.bpm),
            _ => (p.bpm, p.bpm),
        }
    }

    /// Ramp slope in BPM per beat for segment `i` (0 for constant segments).
    fn slope(points: &[TempoPoint], i: usize) -> f64 {
        let (b0, b1) = Self::segment_bpms(points, i);
        if b0 == b1 {
            return 0.0;
        }
        let len = (points[i + 1].at - points[i].at).as_beats_f64();
        (b1 - b0) / len
    }

    /// Seconds elapsed `x` beats into segment `i`.
    fn segment_seconds(points: &[TempoPoint], i: usize, x: f64) -> f64 {
        let b0 = points[i].bpm;
        let k = Self::slope(points, i);
        if k.abs() < 1e-12 {
            60.0 * x / b0
        } else {
            60.0 / k * ((b0 + k * x) / b0).ln()
        }
    }

    /// Beats elapsed `s` seconds into segment `i` (inverse of `segment_seconds`).
    fn segment_beats(points: &[TempoPoint], i: usize, s: f64) -> f64 {
        let b0 = points[i].bpm;
        let k = Self::slope(points, i);
        if k.abs() < 1e-12 {
            s * b0 / 60.0
        } else {
            b0 * ((k * s / 60.0).exp() - 1.0) / k
        }
    }

    /// Index of the segment containing musical position `t` (negative
    /// positions belong to the first segment, extrapolated at its tempo).
    fn segment_at(&self, t: MusicalTime) -> usize {
        match self.points.binary_search_by(|p| p.at.cmp(&t)) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        }
    }

    fn segment_at_seconds(&self, s: f64) -> usize {
        match self.seconds.binary_search_by(|x| x.total_cmp(&s)) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        }
    }

    /// Tempo in BPM at `t`.
    pub fn bpm_at(&self, t: MusicalTime) -> f64 {
        let i = self.segment_at(t);
        let k = Self::slope(&self.points, i);
        let x = (t - self.points[i].at).as_beats_f64().max(0.0);
        self.points[i].bpm + k * x
    }

    /// Seconds from musical zero to `t`.
    pub fn seconds_at(&self, t: MusicalTime) -> f64 {
        let i = self.segment_at(t);
        let x = (t - self.points[i].at).as_beats_f64();
        if x < 0.0 {
            // Before the first point: extrapolate at the first tempo.
            return 60.0 * x / self.points[0].bpm;
        }
        self.seconds[i] + Self::segment_seconds(&self.points, i, x)
    }

    /// Musical position (in fractional beats) at `s` seconds.
    pub fn beats_at_seconds(&self, s: f64) -> f64 {
        if s < 0.0 {
            return s * self.points[0].bpm / 60.0;
        }
        let i = self.segment_at_seconds(s);
        self.points[i].at.as_beats_f64() + Self::segment_beats(&self.points, i, s - self.seconds[i])
    }

    pub fn musical_at_seconds(&self, s: f64) -> MusicalTime {
        let i = if s < 0.0 {
            0
        } else {
            self.segment_at_seconds(s)
        };
        if s < 0.0 {
            return MusicalTime::from_beats_f64(s * self.points[0].bpm / 60.0);
        }
        let x = Self::segment_beats(&self.points, i, s - self.seconds[i]);
        self.points[i].at + MusicalTime((x * TICKS_PER_BEAT as f64).round() as i64)
    }

    /// Fractional sample position of `t`.
    pub fn sample_at_f64(&self, t: MusicalTime, sample_rate: f64) -> f64 {
        self.seconds_at(t) * sample_rate
    }

    /// Sample position of `t`, rounded to the nearest frame.
    pub fn sample_at(&self, t: MusicalTime, sample_rate: f64) -> SampleTime {
        SampleTime(self.sample_at_f64(t, sample_rate).round() as i64)
    }

    /// Musical position at fractional sample position `samples`.
    pub fn musical_at_sample(&self, samples: f64, sample_rate: f64) -> MusicalTime {
        self.musical_at_seconds(samples / sample_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SR: f64 = 48_000.0;

    #[test]
    fn constant_tempo() {
        let m = TempoMap::constant(120.0).unwrap();
        assert_eq!(m.seconds_at(MusicalTime::beats(1)), 0.5);
        assert_eq!(m.sample_at(MusicalTime::beats(4), SR), SampleTime(96_000));
        assert_eq!(m.musical_at_sample(24_000.0, SR), MusicalTime::beats(1));
        assert_eq!(m.bpm_at(MusicalTime::beats(100)), 120.0);
    }

    #[test]
    fn step_change() {
        let m = TempoMap::new(vec![
            TempoPoint {
                at: MusicalTime::ZERO,
                bpm: 120.0,
                ramp: false,
            },
            TempoPoint {
                at: MusicalTime::beats(4),
                bpm: 60.0,
                ramp: false,
            },
        ])
        .unwrap();
        assert!((m.seconds_at(MusicalTime::beats(4)) - 2.0).abs() < 1e-12);
        assert!((m.seconds_at(MusicalTime::beats(5)) - 3.0).abs() < 1e-12);
        assert_eq!(m.bpm_at(MusicalTime::beats(5)), 60.0);
    }

    #[test]
    fn ramp_matches_numeric_integration() {
        let m = TempoMap::new(vec![
            TempoPoint {
                at: MusicalTime::ZERO,
                bpm: 60.0,
                ramp: true,
            },
            TempoPoint {
                at: MusicalTime::beats(8),
                bpm: 180.0,
                ramp: false,
            },
        ])
        .unwrap();
        // Integrate 60/bpm(x) dx over 8 beats numerically.
        let n = 100_000;
        let dx = 8.0 / n as f64;
        let numeric: f64 = (0..n)
            .map(|i| {
                let x = (i as f64 + 0.5) * dx;
                60.0 / (60.0 + 15.0 * x) * dx
            })
            .sum();
        assert!((m.seconds_at(MusicalTime::beats(8)) - numeric).abs() < 1e-6);
        assert!((m.bpm_at(MusicalTime::beats(4)) - 120.0).abs() < 1e-9);
        // After the ramp, tempo holds at 180.
        let after = m.seconds_at(MusicalTime::beats(9)) - m.seconds_at(MusicalTime::beats(8));
        assert!((after - 60.0 / 180.0).abs() < 1e-9);
    }

    #[test]
    fn validation() {
        assert_eq!(TempoMap::new(vec![]).unwrap_err(), TempoError::Empty);
        assert_eq!(
            TempoMap::new(vec![TempoPoint {
                at: MusicalTime::beats(1),
                bpm: 120.0,
                ramp: false
            }])
            .unwrap_err(),
            TempoError::FirstNotAtZero
        );
        assert!(matches!(
            TempoMap::constant(5.0),
            Err(TempoError::OutOfRange(_))
        ));
        assert_eq!(
            TempoMap::new(vec![
                TempoPoint {
                    at: MusicalTime::ZERO,
                    bpm: 120.0,
                    ramp: false
                },
                TempoPoint {
                    at: MusicalTime::ZERO,
                    bpm: 100.0,
                    ramp: false
                },
            ])
            .unwrap_err(),
            TempoError::NotIncreasing
        );
    }

    #[test]
    fn serde_rebuilds_cache_and_validates() {
        let m = TempoMap::new(vec![
            TempoPoint {
                at: MusicalTime::ZERO,
                bpm: 90.0,
                ramp: true,
            },
            TempoPoint {
                at: MusicalTime::beats(16),
                bpm: 140.0,
                ramp: false,
            },
        ])
        .unwrap();
        let json = serde_json::to_string(&m).unwrap();
        let back: TempoMap = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
        assert_eq!(
            back.seconds_at(MusicalTime::beats(20)),
            m.seconds_at(MusicalTime::beats(20))
        );
        let bad = r#"{"points":[{"at":0,"bpm":5000.0}]}"#;
        assert!(serde_json::from_str::<TempoMap>(bad).is_err());
    }

    fn arb_map() -> impl Strategy<Value = TempoMap> {
        prop::collection::vec((1i64..64, 20.0f64..400.0, any::<bool>()), 1..8).prop_map(|segs| {
            let mut at = 0;
            let points = segs
                .into_iter()
                .map(|(len, bpm, ramp)| {
                    let p = TempoPoint {
                        at: MusicalTime::beats(at),
                        bpm,
                        ramp,
                    };
                    at += len;
                    p
                })
                .collect();
            TempoMap::new(points).unwrap()
        })
    }

    proptest! {
        /// Musical → sample → musical stays within one sample (spec §8.7).
        #[test]
        fn round_trip_within_one_sample(m in arb_map(), ticks in -1_000_000_000i64..200_000_000_000) {
            let t = MusicalTime(ticks);
            let s = m.sample_at_f64(t, SR);
            let back = m.musical_at_sample(s, SR);
            let s2 = m.sample_at_f64(back, SR);
            prop_assert!((s - s2).abs() <= 1.0, "{s} vs {s2}");
        }

        #[test]
        fn time_is_monotonic(m in arb_map(), a in 0i64..100_000_000_000, d in 1i64..10_000_000) {
            let t0 = MusicalTime(a);
            let t1 = MusicalTime(a + d);
            prop_assert!(m.seconds_at(t1) > m.seconds_at(t0));
        }
    }
}
