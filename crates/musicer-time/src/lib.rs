//! Time representation for Musicer (spec §8.7).
//!
//! * [`MusicalTime`]: ticks, 705,600 per quarter note.
//! * [`SampleTime`]: frames at the session sample rate.
//! * [`TempoMap`]: musical ↔ real time, with constant and ramped segments.
//! * [`TimeSignatureMap`]: bars and beats.

mod musical;
mod signature;
mod tempo;

pub use musical::{MusicalTime, SampleTime, TICKS_PER_BEAT};
pub use signature::{BarBeatTick, TimeSignature, TimeSignatureMap, TimeSignaturePoint};
pub use tempo::{MAX_BPM, MIN_BPM, TempoError, TempoMap, TempoPoint};
