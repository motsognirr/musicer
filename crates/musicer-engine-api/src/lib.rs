//! Types shared by the engine, devices, backends and UI (spec §8.6.4–§8.6.6).

mod buffer;
mod descriptor;
mod event;
mod live;
mod processor;
mod status;

pub use buffer::AudioBuffer;
pub use descriptor::{
    DeviceDescriptor, DeviceRole, ParamDesc, ParamGroup, ParamMapping, const_param_index,
};
pub use event::{Event, EventKind, MAX_EVENTS_PER_NODE, push_event};
pub use live::{LiveEvent, LiveReceiver, LiveSender, live_channel};
pub use processor::{ProcessConfig, ProcessContext, ProcessStatus, Processor, TransportInfo};
pub use status::{EngineStatus, LaunchStatus, MeterSlot};

/// Largest block the engine processes at once. Host buffers that are larger
/// are split, so nothing ever needs to be reallocated on the audio thread.
pub const MAX_BLOCK: usize = 1024;

/// Identifies a node in the render graph. Keys are stable across plan
/// swaps so processor state carries over.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum NodeKey {
    Device(u64),
    TrackMixer(u64),
    Master,
    Metronome,
}

/// What audio backends call on their real-time thread.
pub trait AudioCallback: Send + 'static {
    /// Fills `outputs` (one slice per channel, all the same length).
    fn process(&mut self, outputs: &mut [&mut [f32]]);
}
