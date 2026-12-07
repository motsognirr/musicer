//! The real-time engine (spec §8.6).
//!
//! The engine never sees the document. The model thread compiles the
//! document into a [`RenderPlan`] (the processing graph), [`Sequences`]
//! (note events per track) and [`TimeMaps`], and sends them as
//! [`EngineMsg`]s. The audio thread swaps them in at the start of a cycle
//! and hands what it replaced to the garbage collector, so it never
//! allocates or frees memory.

mod audio;
pub mod internal;
mod launcher;
mod plan;
mod sequence;

use musicer_core::gc::{GcCollector, gc_queue};
use musicer_engine_api::{EngineStatus, LiveSender, NodeKey, live_channel};
use musicer_time::{MusicalTime, TempoMap, TimeSignatureMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use audio::EngineAudio;
pub use launcher::{ClipNote, Follow, FollowTarget, Launcher, LauncherSlot, LauncherTrack};
pub use plan::{Node, PlanError, RenderPlan};
pub use sequence::{SeqNote, Sequences, TrackSequence};

/// Tracks that can receive live notes at once.
pub const MAX_ARMED: usize = 16;

/// Tempo and meter, as the engine uses them.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeMaps {
    pub tempo: TempoMap,
    pub signature: TimeSignatureMap,
}

/// Messages from the model thread to the audio thread.
///
/// `SetArmed` is large, but boxing it would mean freeing on the audio thread;
/// the queue's slots are allocated once.
#[allow(clippy::large_enum_variant)]
pub enum EngineMsg {
    /// A new processing graph. Nodes marked "carried" take their processor
    /// (and its state) from the current plan.
    Plan(Box<RenderPlan>),
    Sequences(Box<Sequences>),
    /// A new sketch grid. Each track's launch state carries over.
    Launcher(Box<Launcher>),
    /// Launches a grid clip on a track (`slot` is its clip-instance ID), or
    /// stops the track with `None`, at the next multiple of `quantize`
    /// (zero: at once). While stopped, the clip is cued for the next play.
    Launch {
        track: u64,
        slot: Option<u64>,
        quantize: MusicalTime,
    },
    /// New tempo/meter. The playhead keeps its musical position.
    TimeMaps(Box<TimeMaps>),
    Param {
        node: NodeKey,
        index: u32,
        value: f32,
    },
    SetLoop {
        enabled: bool,
        start: MusicalTime,
        end: MusicalTime,
    },
    Play,
    /// Stops; stopping while stopped returns to the start.
    Stop,
    Locate(MusicalTime),
    SetMetronome(bool),
    /// Instrument nodes that receive live notes.
    SetArmed([Option<NodeKey>; MAX_ARMED]),
}

/// Model-thread end of the engine.
pub struct EngineHandle {
    tx: rtrb::Producer<EngineMsg>,
    status: Arc<EngineStatus>,
    sample_rate: f64,
}

impl EngineHandle {
    /// Queues a message. If the queue is full (the audio thread is stalled),
    /// waits up to a second, then drops the message and returns false.
    pub fn send(&mut self, msg: EngineMsg) -> bool {
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut msg = msg;
        loop {
            match self.tx.push(msg) {
                Ok(()) => return true,
                Err(rtrb::PushError::Full(m)) => {
                    if Instant::now() > deadline {
                        return false;
                    }
                    msg = m;
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
    }

    pub fn status(&self) -> &Arc<EngineStatus> {
        &self.status
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }
}

pub struct EngineConfig {
    pub sample_rate: f64,
    pub message_capacity: usize,
    pub live_capacity: usize,
    pub gc_capacity: usize,
}

impl EngineConfig {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            message_capacity: 4096,
            live_capacity: 1024,
            gc_capacity: 1024,
        }
    }
}

/// All the pieces of a new engine, to be handed to their threads.
pub struct Engine {
    /// Goes to the model thread.
    pub handle: EngineHandle,
    /// Goes to the audio backend.
    pub audio: EngineAudio,
    /// Goes to a garbage-collector thread.
    pub gc: GcCollector,
    /// Goes to the UI thread.
    pub live: LiveSender,
}

pub fn create(config: EngineConfig) -> Engine {
    let (tx, rx) = rtrb::RingBuffer::new(config.message_capacity);
    let (live, live_rx) = live_channel(config.live_capacity);
    let (gc_tx, gc) = gc_queue(config.gc_capacity);
    let status = Arc::new(EngineStatus::default());
    status.sample_rate.store(
        config.sample_rate as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
    let audio = EngineAudio::new(config.sample_rate, rx, live_rx, gc_tx, status.clone());
    Engine {
        handle: EngineHandle {
            tx,
            status,
            sample_rate: config.sample_rate,
        },
        audio,
        gc,
        live,
    }
}
