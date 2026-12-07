//! State the audio thread publishes for the UI, via atomics.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct EngineStatus {
    pub playing: AtomicBool,
    /// Playhead in musical ticks.
    pub position_ticks: AtomicI64,
    pub sample_position: AtomicI64,
    /// Frames the audio callback has produced since start, playing or not.
    pub frames_processed: AtomicU64,
    /// Fraction of the buffer period spent processing, as `f32` bits.
    dsp_load: AtomicU32,
    pub xruns: AtomicU64,
    pub sample_rate: AtomicU32,
    pub buffer_size: AtomicU32,
    /// Events dropped because a queue or event list was full.
    pub dropped_events: AtomicU64,
    /// Nodes disabled after their processor panicked.
    pub failed_nodes: AtomicU32,
}

impl EngineStatus {
    pub fn dsp_load(&self) -> f32 {
        f32::from_bits(self.dsp_load.load(Ordering::Relaxed))
    }

    pub fn set_dsp_load(&self, load: f32) {
        self.dsp_load.store(load.to_bits(), Ordering::Relaxed);
    }
}

/// A track's sketch-grid state, published by the audio thread.
///
/// Slots are identified by their clip-instance ID; 0 means none.
#[derive(Debug, Default)]
pub struct LaunchStatus {
    /// The slot playing, or cued to play when the transport starts.
    pub playing: AtomicU64,
    /// The slot waiting for its launch point, or [`LaunchStatus::STOP`]
    /// when the track will stop there.
    pub queued: AtomicU64,
    /// Position within the playing clip, in ticks.
    pub position_ticks: AtomicI64,
}

impl LaunchStatus {
    pub const STOP: u64 = u64::MAX;

    pub fn playing(&self) -> Option<u64> {
        Some(self.playing.load(Ordering::Relaxed)).filter(|v| *v != 0)
    }

    pub fn queued(&self) -> Option<u64> {
        Some(self.queued.load(Ordering::Relaxed)).filter(|v| *v != 0)
    }
}

/// Peak levels of one channel strip since the UI last read them.
#[derive(Debug, Default)]
pub struct MeterSlot {
    left: AtomicU32,
    right: AtomicU32,
}

impl MeterSlot {
    /// Raises the stored peaks. Real-time safe. For non-negative floats the
    /// bit patterns order like the values, so an integer max works.
    pub fn store_max(&self, left: f32, right: f32) {
        self.left
            .fetch_max(left.max(0.0).to_bits(), Ordering::Relaxed);
        self.right
            .fetch_max(right.max(0.0).to_bits(), Ordering::Relaxed);
    }

    /// Returns the peaks since the last call and resets them.
    pub fn take(&self) -> (f32, f32) {
        (
            f32::from_bits(self.left.swap(0, Ordering::Relaxed)),
            f32::from_bits(self.right.swap(0, Ordering::Relaxed)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meter_keeps_the_maximum_until_taken() {
        let m = MeterSlot::default();
        m.store_max(0.5, 0.1);
        m.store_max(0.25, 0.9);
        assert_eq!(m.take(), (0.5, 0.9));
        assert_eq!(m.take(), (0.0, 0.0));
    }
}
