use serde::{Deserialize, Serialize};
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

/// Ticks per quarter note: 2⁶·3²·5²·7². Divisible by every common tuplet
/// and by every power-of-two subdivision down to 1/256 notes.
pub const TICKS_PER_BEAT: i64 = 705_600;

/// A position or duration in musical time, in ticks of [`TICKS_PER_BEAT`].
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct MusicalTime(pub i64);

impl MusicalTime {
    pub const ZERO: Self = Self(0);
    pub const MAX: Self = Self(i64::MAX);
    pub const MIN: Self = Self(i64::MIN);

    /// Whole quarter-note beats.
    pub const fn beats(n: i64) -> Self {
        Self(n * TICKS_PER_BEAT)
    }

    /// `num/den` of a whole note, e.g. `fraction(1, 16)` is a sixteenth note.
    /// Exact for every denominator dividing `4 * TICKS_PER_BEAT`.
    pub const fn fraction(num: i64, den: i64) -> Self {
        Self(num * 4 * TICKS_PER_BEAT / den)
    }

    pub fn from_beats_f64(beats: f64) -> Self {
        Self((beats * TICKS_PER_BEAT as f64).round() as i64)
    }

    pub fn as_beats_f64(self) -> f64 {
        self.0 as f64 / TICKS_PER_BEAT as f64
    }

    pub const fn ticks(self) -> i64 {
        self.0
    }

    /// Largest multiple of `grid` that is `<= self`. `grid` must be positive.
    pub fn floor_to(self, grid: MusicalTime) -> Self {
        Self(self.0.div_euclid(grid.0) * grid.0)
    }

    /// Nearest multiple of `grid`. `grid` must be positive.
    pub fn round_to(self, grid: MusicalTime) -> Self {
        let lower = self.floor_to(grid);
        if (self.0 - lower.0) * 2 >= grid.0 {
            Self(lower.0 + grid.0)
        } else {
            lower
        }
    }

    /// `self` modulo `length`, in `0..length`. `length` must be positive.
    pub fn wrap(self, length: MusicalTime) -> Self {
        Self(self.0.rem_euclid(length.0))
    }

    pub fn max(self, other: Self) -> Self {
        if self >= other { self } else { other }
    }

    pub fn min(self, other: Self) -> Self {
        if self <= other { self } else { other }
    }
}

impl Add for MusicalTime {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}
impl Sub for MusicalTime {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}
impl AddAssign for MusicalTime {
    fn add_assign(&mut self, rhs: Self) {
        self.0 += rhs.0;
    }
}
impl SubAssign for MusicalTime {
    fn sub_assign(&mut self, rhs: Self) {
        self.0 -= rhs.0;
    }
}
impl Neg for MusicalTime {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

/// A position or duration in sample frames at the session sample rate.
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct SampleTime(pub i64);

impl Add for SampleTime {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}
impl Sub for SampleTime {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_subdivisions_are_exact() {
        for den in [1, 2, 4, 8, 16, 32, 64, 128, 256] {
            let t = MusicalTime::fraction(1, den);
            assert_eq!(t.0 * den, 4 * TICKS_PER_BEAT, "1/{den}");
        }
        for tuplet in [3, 5, 6, 7, 9, 10, 12] {
            assert_eq!(TICKS_PER_BEAT % tuplet, 0, "beat divisible by {tuplet}");
        }
        // Sixteenth-note triplets and 64th-note triplets.
        assert_eq!((4 * TICKS_PER_BEAT) % (16 * 3), 0);
        assert_eq!((4 * TICKS_PER_BEAT) % (64 * 3), 0);
    }

    #[test]
    fn grid_helpers() {
        let s = MusicalTime::fraction(1, 16);
        assert_eq!(MusicalTime(s.0 + 1).floor_to(s), s);
        assert_eq!(MusicalTime(-1).floor_to(s), MusicalTime(-s.0));
        assert_eq!(MusicalTime(s.0 / 2).round_to(s), s);
        assert_eq!(MusicalTime(s.0 / 2 - 1).round_to(s), MusicalTime::ZERO);
        assert_eq!(
            MusicalTime::beats(5).wrap(MusicalTime::beats(4)),
            MusicalTime::beats(1)
        );
        assert_eq!(
            MusicalTime::beats(-1).wrap(MusicalTime::beats(4)),
            MusicalTime::beats(3)
        );
    }
}
