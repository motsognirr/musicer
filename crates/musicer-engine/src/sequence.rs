//! Turns note sequences into sample-accurate events (spec §8.6.2).
//!
//! Sequences hold only note starts and ends in musical time. The engine
//! tracks sounding notes itself and releases each when the playhead passes
//! its end, so editing or deleting a sounding note can never leave it
//! stuck: it plays out the length it started with.

use crate::TimeMaps;
use crate::launcher::Ownership;
use crate::plan::RenderPlan;
use musicer_engine_api::{Event, EventKind, NodeKey};
use musicer_time::MusicalTime;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeqNote {
    pub start: MusicalTime,
    pub end: MusicalTime,
    pub key: u8,
    pub velocity: f32,
    /// Unique among notes that can sound at the same time on this target.
    pub id: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackSequence {
    /// The node that receives the notes (the track's instrument).
    pub target: NodeKey,
    /// Sorted by start.
    pub notes: Vec<SeqNote>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sequences {
    pub tracks: Vec<TrackSequence>,
}

#[derive(Clone, Copy, Debug)]
struct ActiveNote {
    target: NodeKey,
    id: u32,
    key: u8,
    end: MusicalTime,
    /// Offset of its note-on, if it started in the current block.
    on_offset: Option<u32>,
}

/// Maximum simultaneously sounding sequenced notes across all tracks.
pub(crate) const MAX_ACTIVE: usize = 4096;

pub(crate) struct Sequencer {
    active: Vec<ActiveNote>,
    pub(crate) dropped: u64,
}

/// One contiguous stretch of the timeline within a block.
pub(crate) struct Segment {
    /// Timeline sample at the start of the segment.
    pub start_sample: i64,
    /// Offset of the segment within the block.
    pub offset: u32,
    pub len: u32,
    /// Musical range `[from, to)` the segment covers.
    pub from: MusicalTime,
    pub to: MusicalTime,
}

impl Segment {
    /// The block offset of musical time `t`, clamped to the segment.
    pub(crate) fn offset_of(&self, time: &TimeMaps, sample_rate: f64, t: MusicalTime) -> u32 {
        let last = (self.len - 1) as i64;
        let s = time.tempo.sample_at_f64(t, sample_rate).round() as i64 - self.start_sample;
        self.offset + s.clamp(0, last) as u32
    }
}

impl Sequencer {
    pub(crate) fn new() -> Self {
        Self {
            active: Vec::with_capacity(MAX_ACTIVE),
            dropped: 0,
        }
    }

    pub(crate) fn begin_block(&mut self) {
        for a in &mut self.active {
            a.on_offset = None;
        }
    }

    /// Forgets notes whose target no longer exists (after a plan swap).
    pub(crate) fn retain_targets(&mut self, plan: &RenderPlan) {
        self.active.retain(|a| plan.find(a.target).is_some());
    }

    pub(crate) fn release_all(&mut self, plan: &mut RenderPlan, offset: u32) {
        for a in self.active.drain(..) {
            plan.push_event(
                a.target,
                Event {
                    offset,
                    kind: EventKind::NoteOff {
                        note_id: a.id,
                        key: a.key,
                    },
                },
            );
        }
    }

    pub(crate) fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Emits timeline events for one segment. A track playing a grid clip
    /// (`owner`) starts no timeline notes, and its sounding ones end where
    /// the clip took over.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn segment(
        &mut self,
        plan: &mut RenderPlan,
        sequences: Option<&Sequences>,
        time: &TimeMaps,
        sample_rate: f64,
        seg: &Segment,
        metronome: bool,
        owner: &dyn Fn(NodeKey) -> Ownership,
    ) {
        let offset_of = |t: MusicalTime| seg.offset_of(time, sample_rate, t);

        if let Some(seqs) = sequences {
            for track in &seqs.tracks {
                let Some(node) = plan.find(track.target) else {
                    continue;
                };
                let own = owner(track.target);
                let first = track.notes.partition_point(|n| n.start < seg.from);
                for n in &track.notes[first..] {
                    if n.start >= seg.to {
                        break;
                    }
                    let at = offset_of(n.start);
                    if own.at(at) {
                        continue;
                    }
                    if self.active.len() == self.active.capacity() {
                        self.dropped += 1;
                        continue;
                    }
                    let kind = EventKind::NoteOn {
                        note_id: n.id,
                        key: n.key,
                        velocity: n.velocity,
                    };
                    if plan.push_event_at(node, Event { offset: at, kind }) {
                        self.active.push(ActiveNote {
                            target: track.target,
                            id: n.id,
                            key: n.key,
                            end: n.end,
                            on_offset: Some(at),
                        });
                    } else {
                        self.dropped += 1;
                    }
                }
            }
        }

        let seg_end = seg.offset + seg.len;
        let mut i = 0;
        while i < self.active.len() {
            let a = self.active[i];
            let ends = (a.end < seg.to).then(|| offset_of(a.end.max(seg.from)));
            // A note that started at or after the takeover came after the
            // clip stopped again in this segment: it isn't cut.
            let cut = owner(a.target)
                .since(seg.offset)
                .filter(|&c| a.on_offset.is_none_or(|on| on < c));
            let mut at = match (ends, cut) {
                (Some(e), Some(c)) => e.min(c),
                (Some(x), None) | (None, Some(x)) => x,
                (None, None) => {
                    i += 1;
                    continue;
                }
            };
            if let Some(on) = a.on_offset
                && at <= on
            {
                if on + 1 < seg_end {
                    at = on + 1;
                } else {
                    // Started on the last sample: release next block.
                    i += 1;
                    continue;
                }
            }
            plan.push_event(
                a.target,
                Event {
                    offset: at,
                    kind: EventKind::NoteOff {
                        note_id: a.id,
                        key: a.key,
                    },
                },
            );
            self.active.swap_remove(i);
        }

        if metronome && let Some(m) = plan.metronome() {
            let (mut beat, mut downbeat) = time.signature.next_beat(seg.from);
            while beat < seg.to {
                let velocity = if downbeat { 1.0 } else { 0.6 };
                let kind = EventKind::NoteOn {
                    note_id: 0,
                    key: 0,
                    velocity,
                };
                plan.push_event_at(
                    m,
                    Event {
                        offset: offset_of(beat),
                        kind,
                    },
                );
                (beat, downbeat) = time.signature.next_beat(beat + MusicalTime(1));
            }
        }
    }
}
