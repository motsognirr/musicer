//! Stable, random 64-bit identifiers (spec §8.4).
//!
//! Every entity in a project gets a random `u64` that is never reused. IDs
//! are random rather than sequential so that content pasted between projects
//! (and, later, merged edits) practically never collides.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// A splitmix64 generator. Deterministic for a given seed, which tests use.
#[derive(Debug)]
pub struct IdGen {
    state: AtomicU64,
}

impl IdGen {
    pub const fn with_seed(seed: u64) -> Self {
        Self {
            state: AtomicU64::new(seed),
        }
    }

    /// Returns the next non-zero ID. Zero is reserved as "no ID".
    pub fn next(&self) -> u64 {
        loop {
            let s = self
                .state
                .fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed)
                .wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            if z != 0 {
                return z;
            }
        }
    }
}

static GLOBAL: IdGen = IdGen::with_seed(0);
static SEEDED: std::sync::Once = std::sync::Once::new();

/// Next ID from the process-wide generator, seeded from the clock and PID.
pub fn next_id() -> u64 {
    SEEDED.call_once(|| {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678);
        let seed = nanos ^ ((std::process::id() as u64) << 32);
        GLOBAL.state.store(seed, Ordering::Relaxed);
    });
    GLOBAL.next()
}

/// Declares a `Copy` newtype around a `u64` ID with serde support. The
/// calling crate must depend on `serde` with the `derive` feature.
#[macro_export]
macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug,
            ::serde::Serialize, ::serde::Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u64);

        impl $name {
            /// A fresh ID from the process-wide generator.
            pub fn new() -> Self {
                Self($crate::id::next_id())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                write!(f, "{:016x}", self.0)
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn seeded_generator_is_deterministic_and_non_zero() {
        let a = IdGen::with_seed(42);
        let b = IdGen::with_seed(42);
        for _ in 0..1000 {
            let x = a.next();
            assert_ne!(x, 0);
            assert_eq!(x, b.next());
        }
    }

    #[test]
    fn global_ids_are_unique() {
        let ids: HashSet<u64> = (0..10_000).map(|_| next_id()).collect();
        assert_eq!(ids.len(), 10_000);
    }
}
