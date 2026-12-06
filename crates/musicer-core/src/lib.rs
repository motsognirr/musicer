//! Shared identifiers and real-time-safe utilities used across Musicer.

pub mod gc;
pub mod id;

pub use id::{IdGen, next_id};
