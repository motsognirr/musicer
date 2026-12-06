//! DSP primitives (spec §8.8). Nothing in a processing path allocates.

pub mod blep;
mod curve_env;
mod denormal;
mod envelope;
mod filter;
mod gain;
mod oscillator;
mod smoother;
mod util;

pub use curve_env::{EnvParams, Envelope, Stage, curve};
pub use denormal::DenormalGuard;
pub use envelope::{Adsr, AdsrParams};
pub use filter::{Ladder, LadderCoefs, Svf, SvfCoefs, SvfOut, prewarp};
pub use gain::{SILENCE_DB, db_to_gain, gain_to_db, pan_gains};
pub use oscillator::{SinePhase, midi_to_hz};
pub use smoother::LinearSmoother;
pub use util::{Rng, hz_to_note, note_to_hz, soft_clip};
