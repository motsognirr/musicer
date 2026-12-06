//! Live note input from the UI to the audio thread (spec §6.6.1, §8.3).
//!
//! Live notes skip the model thread for low latency: the UI pushes them on
//! its own single-producer ring buffer and the audio thread drains it.

use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LiveEvent {
    NoteOn {
        key: u8,
        velocity: f32,
        at: Instant,
    },
    NoteOff {
        key: u8,
        at: Instant,
    },
    Sustain {
        on: bool,
        at: Instant,
    },
    /// Releases every live note (focus loss, leaving play mode).
    AllNotesOff,
}

pub struct LiveSender {
    producer: rtrb::Producer<LiveEvent>,
}

pub struct LiveReceiver {
    consumer: rtrb::Consumer<LiveEvent>,
}

pub fn live_channel(capacity: usize) -> (LiveSender, LiveReceiver) {
    let (producer, consumer) = rtrb::RingBuffer::new(capacity);
    (LiveSender { producer }, LiveReceiver { consumer })
}

impl LiveSender {
    /// Returns false if the queue is full (the event is dropped).
    pub fn send(&mut self, event: LiveEvent) -> bool {
        self.producer.push(event).is_ok()
    }
}

impl LiveReceiver {
    pub fn pop(&mut self) -> Option<LiveEvent> {
        self.consumer.pop().ok()
    }
}
