use crate::{AudioBuffer, Event};
use musicer_time::MusicalTime;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessConfig {
    pub sample_rate: f64,
    pub max_block: usize,
}

/// Transport state at the start of the block.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TransportInfo {
    pub playing: bool,
    pub bpm: f64,
    pub position: MusicalTime,
    pub sample_position: i64,
    pub sample_rate: f64,
}

pub struct ProcessContext<'a> {
    /// Sum of the node's inputs (silence if it has none).
    pub input: &'a AudioBuffer,
    pub output: &'a mut AudioBuffer,
    /// Sorted by offset, then by [`crate::EventKind::order`].
    pub events: &'a [Event],
    pub transport: &'a TransportInfo,
    pub frames: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessStatus {
    Continue,
    /// Output after this block is silent until new events or input arrive,
    /// so the engine may skip this node until then. The current block's
    /// output (which may still hold a tail) is used as is.
    Sleep,
}

/// A unit of audio processing: an instrument, effect or internal node.
pub trait Processor: Send {
    /// Prepares for processing. Called off the audio thread; may allocate.
    fn activate(&mut self, config: &ProcessConfig);

    /// Sets a parameter before processing starts. Called off the audio thread.
    fn set_param(&mut self, index: u32, value: f32);

    /// Processes one block. Called on the audio thread: must not allocate,
    /// lock, block or do I/O.
    fn process(&mut self, ctx: &mut ProcessContext<'_>) -> ProcessStatus;

    /// Latency in samples, for delay compensation.
    fn latency(&self) -> u32 {
        0
    }
}
