//! DSP primitives (spec §8.8). Nothing in a processing path allocates.

mod denormal;
mod envelope;
mod gain;
mod oscillator;
mod smoother;

pub use denormal::DenormalGuard;
pub use envelope::{Adsr, AdsrParams};
pub use gain::{SILENCE_DB, db_to_gain, gain_to_db, pan_gains};
pub use oscillator::{SinePhase, midi_to_hz};
pub use smoother::LinearSmoother;
