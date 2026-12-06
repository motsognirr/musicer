/// An event at a sample offset within the current block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub offset: u32,
    pub kind: EventKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// Note IDs follow the CLAP model: each sounding note has its own ID,
    /// which later carries per-note expressions.
    NoteOn {
        note_id: u32,
        key: u8,
        velocity: f32,
    },
    NoteOff {
        note_id: u32,
        key: u8,
    },
    /// A parameter's new base value. Built-in devices receive normalized
    /// values; internal engine nodes document their own units.
    Param {
        index: u32,
        value: f32,
    },
    /// A raw MIDI 1.0 channel message (e.g. sustain: `[0xB0, 64, 127]`).
    Midi1 {
        data: [u8; 3],
    },
    /// Release every sounding note.
    AllNotesOff,
}

impl EventKind {
    /// Order of events that share an offset: releases before parameter
    /// changes before new notes, so a re-struck key never cuts itself off.
    pub fn order(&self) -> u8 {
        match self {
            EventKind::AllNotesOff => 0,
            EventKind::NoteOff { .. } => 1,
            EventKind::Param { .. } => 2,
            EventKind::Midi1 { .. } => 3,
            EventKind::NoteOn { .. } => 4,
        }
    }

    pub fn sustain(on: bool) -> Self {
        EventKind::Midi1 {
            data: [0xB0, 64, if on { 127 } else { 0 }],
        }
    }
}

/// Capacity of each node's event list. Events beyond it are dropped.
pub const MAX_EVENTS_PER_NODE: usize = 2048;

/// Pushes without ever growing `events` (real-time safe). Returns false if full.
#[inline]
pub fn push_event(events: &mut Vec<Event>, event: Event) -> bool {
    if events.len() < events.capacity() {
        events.push(event);
        true
    } else {
        false
    }
}
