//! The sketch-grid clip launcher (spec §6.2.1, §8.6.2).
//!
//! Each track plays at most one grid clip, looping it from the moment it
//! was launched. Launches wait for the next multiple of their quantization
//! on the launcher's own clock, which starts at the transport position when
//! playback starts and then runs on without wrapping at the loop region, so
//! a timeline loop never restarts or shifts grid clips.
//!
//! Launched clips survive a transport stop: they are cued and restart from
//! their beginning when playback resumes. While a track plays a grid clip,
//! its timeline is silent.

use crate::TimeMaps;
use crate::plan::RenderPlan;
use crate::sequence::Segment;
use musicer_engine_api::{Event, EventKind, LaunchStatus, NodeKey};
use musicer_time::MusicalTime;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// A note of a grid clip, relative to the clip start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipNote {
    pub start: MusicalTime,
    /// At most the clip length.
    pub end: MusicalTime,
    pub key: u8,
    pub velocity: f32,
    pub id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowTarget {
    Next,
    Previous,
    First,
    /// Another clip at random.
    Other,
    /// Any clip at random, possibly the same.
    Any,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Follow {
    pub target: FollowTarget,
    /// At least 1.
    pub after_loops: u32,
    /// 0..=1.
    pub chance: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LauncherSlot {
    /// The slot's clip-instance ID (non-zero).
    pub id: u64,
    pub length: MusicalTime,
    /// Sorted by start; every start is within the clip length.
    pub notes: Vec<ClipNote>,
    pub follow: Option<Follow>,
}

#[derive(Clone, Copy, Debug)]
struct Playing {
    slot: u64,
    /// Launcher-clock time of the clip's first loop.
    start: MusicalTime,
    /// The follow action is considered `after_loops` loops after this.
    follow_from: MusicalTime,
    /// Distinguishes launches of the same clip in note IDs.
    seq: u32,
}

#[derive(Clone, Copy, Debug)]
struct Queued {
    /// `None` stops the track.
    slot: Option<u64>,
    at: MusicalTime,
}

#[derive(Clone, Copy, Debug, Default)]
struct TrackState {
    playing: Option<Playing>,
    queued: Option<Queued>,
}

/// Whether a track plays a grid clip in the current segment, from its
/// state at the segment's start and end and its first and last start or
/// stop in it. Between those two it counts as playing, so with several
/// changes in one segment the timeline stays silent rather than doubling
/// the clip.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ownership {
    start: bool,
    now: bool,
    /// Block offsets of the first and last start or stop.
    first: Option<u32>,
    last: Option<u32>,
}

impl Ownership {
    /// At a block offset in the segment.
    pub(crate) fn at(self, offset: u32) -> bool {
        match (self.first, self.last) {
            (Some(f), _) if offset < f => self.start,
            (_, Some(l)) if offset < l => true,
            _ => self.now,
        }
    }

    /// Where the grid first took the track over in a segment that starts
    /// at `seg_offset`, if it did.
    pub(crate) fn since(self, seg_offset: u32) -> Option<u32> {
        if self.start {
            Some(seg_offset)
        } else {
            self.first
        }
    }
}

pub struct LauncherTrack {
    /// The document's track ID.
    pub track: u64,
    /// The instrument that receives the notes.
    pub target: Option<NodeKey>,
    /// One per scene; `None` is an empty cell.
    pub slots: Vec<Option<LauncherSlot>>,
    pub status: Arc<LaunchStatus>,
    state: TrackState,
    /// Grid ownership in the current segment.
    own: Ownership,
}

impl LauncherTrack {
    pub fn new(
        track: u64,
        target: Option<NodeKey>,
        slots: Vec<Option<LauncherSlot>>,
        status: Arc<LaunchStatus>,
    ) -> Self {
        Self {
            track,
            target,
            slots,
            status,
            state: TrackState::default(),
            own: Ownership::default(),
        }
    }

    fn slot(&self, id: u64) -> Option<(usize, &LauncherSlot)> {
        self.slots
            .iter()
            .enumerate()
            .find_map(|(i, s)| s.as_ref().filter(|s| s.id == id).map(|s| (i, s)))
    }
}

/// The grid as the engine plays it. Built by the compiler; the launcher
/// state of each track carries over when a new one is swapped in.
#[derive(Default)]
pub struct Launcher {
    pub tracks: Vec<LauncherTrack>,
    /// Track indices sorted by target, for lookups on the audio thread.
    by_target: Vec<(NodeKey, usize)>,
}

impl Launcher {
    pub fn new(tracks: Vec<LauncherTrack>) -> Self {
        let mut by_target: Vec<_> = tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.target.map(|k| (k, i)))
            .collect();
        by_target.sort_unstable();
        Self { tracks, by_target }
    }

    /// The track whose clips play on `target`.
    fn track_for(&self, target: NodeKey) -> Option<&LauncherTrack> {
        let i = self
            .by_target
            .binary_search_by_key(&target, |&(k, _)| k)
            .ok()?;
        self.tracks.get(self.by_target[i].1)
    }
}

#[derive(Clone, Copy, Debug)]
struct ActiveNote {
    target: NodeKey,
    slot: u64,
    id: u32,
    key: u8,
    end: MusicalTime,
    on_offset: Option<u32>,
}

const MAX_ACTIVE: usize = 2048;
/// Loops of one clip emitted per segment at most (guards tiny clips).
const MAX_LOOPS_PER_SEGMENT: usize = 256;
/// Launches and follow actions handled per track and segment at most;
/// the rest happen at the start of the next segment, and the notes in
/// between are skipped. Only clips a few samples long get there.
const MAX_SWITCHES_PER_SEGMENT: usize = 64;

pub(crate) struct ClipLauncher {
    table: Option<Box<Launcher>>,
    active: Vec<ActiveNote>,
    clock: MusicalTime,
    rng: u64,
    seq: u32,
    pub(crate) dropped: u64,
}

fn note_id(slot: u64, note: u64, iteration: i64, seq: u32) -> u32 {
    let mut h: u64 = 0x84222325cbf29ce4;
    for v in [slot, note, iteration as u64, seq as u64] {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
        h ^= h >> 29;
    }
    (h as u32) & 0x7FFF_FFFF
}

fn next_multiple(t: MusicalTime, grid: MusicalTime) -> MusicalTime {
    if grid.0 <= 0 {
        return t;
    }
    MusicalTime((t.0 + grid.0 - 1).div_euclid(grid.0) * grid.0)
}

impl ClipLauncher {
    pub(crate) fn new() -> Self {
        Self {
            table: None,
            active: Vec::with_capacity(MAX_ACTIVE),
            clock: MusicalTime::ZERO,
            rng: 0x2545_F491_4F6C_DD1D,
            seq: 0,
            dropped: 0,
        }
    }

    fn next_seq(&mut self) -> u32 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    /// xorshift64*: a uniform value in `0..n`.
    fn random(&mut self, n: usize) -> usize {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let r = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((r >> 32) as usize * n) >> 32
    }

    fn chance(&mut self, p: f32) -> bool {
        p >= 1.0 || (self.random(1 << 24) as f32) < p * (1 << 24) as f32
    }

    /// Swaps in a new table, carrying each track's state over. Returns the
    /// old table for the garbage collector.
    pub(crate) fn swap(&mut self, mut new: Box<Launcher>) -> Option<Box<Launcher>> {
        if let Some(old) = &self.table {
            for t in &mut new.tracks {
                let Some(o) = old.tracks.iter().find(|o| o.track == t.track) else {
                    continue;
                };
                let mut state = o.state;
                if state.playing.is_some_and(|p| t.slot(p.slot).is_none()) {
                    // Its clip was deleted; its notes are released as orphans.
                    state.playing = None;
                }
                if let Some(q) = state.queued
                    && q.slot.is_some_and(|s| t.slot(s).is_none())
                {
                    state.queued = None;
                }
                t.state = state;
            }
        }
        self.table.replace(new)
    }

    /// Launches `slot` on `track` (or stops it, with `None`) at the next
    /// multiple of `quantize`. While the transport is stopped the clip is
    /// cued at once.
    pub(crate) fn launch(
        &mut self,
        track: u64,
        slot: Option<u64>,
        quantize: MusicalTime,
        transport_playing: bool,
    ) {
        let clock = self.clock;
        let seq = self.next_seq();
        let Some(t) = self
            .table
            .as_mut()
            .and_then(|tab| tab.tracks.iter_mut().find(|t| t.track == track))
        else {
            return;
        };
        if slot.is_some_and(|s| t.slot(s).is_none()) {
            return;
        }
        if transport_playing {
            t.state.queued = Some(Queued {
                slot,
                at: next_multiple(clock, quantize),
            });
        } else {
            t.state.queued = None;
            t.state.playing = slot.map(|slot| Playing {
                slot,
                start: clock,
                follow_from: clock,
                seq,
            });
        }
    }

    /// Playback starts at `position`: cued clips start from their beginning.
    pub(crate) fn on_play(&mut self, position: MusicalTime) {
        self.clock = position;
        let Some(tab) = self.table.as_mut() else {
            return;
        };
        for t in &mut tab.tracks {
            if let Some(p) = &mut t.state.playing {
                self.seq = self.seq.wrapping_add(1);
                p.start = position;
                p.follow_from = position;
                p.seq = self.seq;
            }
        }
    }

    /// Playback stops: pending launches take effect as cues.
    pub(crate) fn on_stop(&mut self) {
        let clock = self.clock;
        let Some(tab) = self.table.as_mut() else {
            return;
        };
        for t in &mut tab.tracks {
            if let Some(q) = t.state.queued.take() {
                self.seq = self.seq.wrapping_add(1);
                t.state.playing = q.slot.map(|slot| Playing {
                    slot,
                    start: clock,
                    follow_from: clock,
                    seq: self.seq,
                });
            }
        }
    }

    /// Whether `target`'s track is playing a grid clip (its timeline is
    /// then silent).
    /// Whether a grid clip plays on `target` during the current segment,
    /// which silences its timeline.
    pub(crate) fn ownership(&self, target: NodeKey) -> Ownership {
        self.table
            .as_ref()
            .and_then(|tab| tab.track_for(target))
            .map_or(Ownership::default(), |t| t.own)
    }

    /// Forgets notes whose target no longer exists (after a plan swap).
    pub(crate) fn retain_targets(&mut self, plan: &RenderPlan) {
        self.active.retain(|a| plan.find(a.target).is_some());
    }

    /// Releases every sounding note. Returns false if some didn't fit in
    /// their node's event list: those stay for a retry next block.
    pub(crate) fn release_all(&mut self, plan: &mut RenderPlan, offset: u32) -> bool {
        self.active.retain(|a| {
            let queued = plan.push_event(
                a.target,
                Event {
                    offset,
                    kind: EventKind::NoteOff {
                        note_id: a.id,
                        key: a.key,
                    },
                },
            );
            !queued && plan.find(a.target).is_some()
        });
        self.active.is_empty()
    }

    pub(crate) fn begin_block(&mut self) {
        for a in &mut self.active {
            a.on_offset = None;
        }
    }

    pub(crate) fn active_count(&self) -> usize {
        self.active.len()
    }

    /// Releases sounding notes for which `release_at` gives a time, at that
    /// time. A note can't end on the sample it started: its release moves
    /// one sample later, or to the next block.
    fn release_where(
        active: &mut Vec<ActiveNote>,
        plan: &mut RenderPlan,
        seg: &Segment,
        offset_of: &dyn Fn(MusicalTime) -> u32,
        release_at: impl Fn(&ActiveNote) -> Option<MusicalTime>,
    ) {
        let seg_end = seg.offset + seg.len;
        let mut i = 0;
        while i < active.len() {
            let a = active[i];
            let Some(t) = release_at(&a) else {
                i += 1;
                continue;
            };
            let mut at = offset_of(t);
            if let Some(on) = a.on_offset
                && at <= on
            {
                if on + 1 < seg_end {
                    at = on + 1;
                } else {
                    i += 1;
                    continue;
                }
            }
            let queued = plan.push_event(
                a.target,
                Event {
                    offset: at,
                    kind: EventKind::NoteOff {
                        note_id: a.id,
                        key: a.key,
                    },
                },
            );
            // A full event list keeps the note for a retry next block, or
            // it would hang. A node that is gone has nothing to release.
            if queued || plan.find(a.target).is_none() {
                active.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Emits the grid's events for one segment of playback and advances the
    /// launcher clock by the segment's length.
    pub(crate) fn segment(
        &mut self,
        plan: &mut RenderPlan,
        time: &TimeMaps,
        sample_rate: f64,
        seg: &Segment,
    ) {
        let a = self.clock;
        let b = a + (seg.to - seg.from);
        self.clock = b;
        let Some(mut tab) = self.table.take() else {
            return;
        };
        let offset_of = |t: MusicalTime| seg.offset_of(time, sample_rate, seg.from + (t - a));

        // Notes of clips that no longer play (deleted, or replaced in a
        // table swap) end now.
        let release_from = a;
        Self::release_where(&mut self.active, plan, seg, &offset_of, |n| {
            let playing = tab.track_for(n.target).and_then(|t| t.state.playing);
            (playing.is_none_or(|p| p.slot != n.slot)).then_some(release_from)
        });

        for ti in 0..tab.tracks.len() {
            let playing = tab.tracks[ti].state.playing.is_some();
            tab.tracks[ti].own = Ownership {
                start: playing,
                now: playing,
                first: None,
                last: None,
            };
            let mut cur = a;
            for _ in 0..MAX_SWITCHES_PER_SEGMENT {
                let track = &tab.tracks[ti];
                let state = track.state;
                let queued_at = state.queued.map(|q| q.at).filter(|t| *t < b);
                let follow_at = state.playing.and_then(|p| {
                    let (_, slot) = track.slot(p.slot)?;
                    let f = slot.follow?;
                    let period = slot.length.0 * f.after_loops.max(1) as i64;
                    if period <= 0 {
                        return None;
                    }
                    let mut next = p.follow_from.0 + period;
                    if next < cur.0 {
                        next += (cur.0 - next + period - 1) / period * period;
                    }
                    Some(MusicalTime(next)).filter(|t| *t < b)
                });
                let event = match (queued_at, follow_at) {
                    (Some(q), Some(f)) => Some(q.min(f)),
                    (q, f) => q.or(f),
                };
                let until = event.unwrap_or(b);
                if let (Some(p), Some(target)) = (state.playing, track.target)
                    && let Some((_, slot)) = track.slot(p.slot)
                {
                    self.emit(plan, target, p, slot, cur, until, &offset_of);
                }
                let Some(t) = event else { break };

                // A queued launch wins over a follow action at the same time.
                let next = if queued_at == Some(t) {
                    let q = state.queued.expect("queued");
                    tab.tracks[ti].state.queued = None;
                    Some(q.slot)
                } else {
                    let p = state.playing.expect("follow implies playing");
                    self.follow(&tab.tracks[ti], p.slot)
                };
                match next {
                    Some(slot) => {
                        if let Some(target) = tab.tracks[ti].target {
                            Self::release_where(&mut self.active, plan, seg, &offset_of, |n| {
                                (n.target == target).then_some(n.end.min(t))
                            });
                        }
                        let seq = self.next_seq();
                        let own = &mut tab.tracks[ti].own;
                        if own.now != slot.is_some() {
                            let at = offset_of(t);
                            own.now = slot.is_some();
                            own.first.get_or_insert(at);
                            own.last = Some(at);
                        }
                        tab.tracks[ti].state.playing = slot.map(|slot| Playing {
                            slot,
                            start: t,
                            follow_from: t,
                            seq,
                        });
                    }
                    None => {
                        // The follow action's chance failed: try again later.
                        if let Some(p) = &mut tab.tracks[ti].state.playing {
                            p.follow_from = t;
                        }
                    }
                }
                cur = t;
            }
        }

        Self::release_where(&mut self.active, plan, seg, &offset_of, |n| {
            (n.end < b).then_some(n.end.max(a))
        });
        self.table = Some(tab);
    }

    /// The slot a follow action launches: `Some(None)` stops the track,
    /// `None` keeps the clip playing.
    fn follow(&mut self, track: &LauncherTrack, playing: u64) -> Option<Option<u64>> {
        let (current, slot) = track.slot(playing)?;
        let f = slot.follow?;
        if !self.chance(f.chance) {
            return None;
        }
        let n = track.slots.len();
        let filled = |i: &usize| track.slots[*i].is_some();
        let id = |i: usize| track.slots[i].as_ref().map(|s| s.id);
        let pick = match f.target {
            FollowTarget::Stop => return Some(None),
            FollowTarget::Next => (1..=n).map(|d| (current + d) % n).find(filled),
            FollowTarget::Previous => (1..=n).map(|d| (current + n - d) % n).find(filled),
            FollowTarget::First => (0..n).find(filled),
            FollowTarget::Other | FollowTarget::Any => {
                let include_self = f.target == FollowTarget::Any;
                let eligible = |i: &usize| filled(i) && (include_self || *i != current);
                let count = (0..n).filter(eligible).count();
                if count == 0 {
                    return None;
                }
                let k = self.random(count);
                (0..n).filter(eligible).nth(k)
            }
        };
        pick.map(id)
    }

    /// Note-ons of `slot`, playing since `p.start`, within `[from, to)` of
    /// the launcher clock.
    #[allow(clippy::too_many_arguments)]
    fn emit(
        &mut self,
        plan: &mut RenderPlan,
        target: NodeKey,
        p: Playing,
        slot: &LauncherSlot,
        from: MusicalTime,
        to: MusicalTime,
        offset_of: &dyn Fn(MusicalTime) -> u32,
    ) {
        let len = slot.length.0;
        if len <= 0 || from >= to || slot.notes.is_empty() {
            return;
        }
        let Some(node) = plan.find(target) else {
            return;
        };
        let mut k = (from.0 - p.start.0).div_euclid(len);
        for _ in 0..MAX_LOOPS_PER_SEGMENT {
            let base = p.start.0 + k * len;
            if base >= to.0 {
                break;
            }
            let lo = from.0 - base;
            let hi = to.0 - base;
            let first = slot.notes.partition_point(|n| n.start.0 < lo);
            for n in &slot.notes[first..] {
                if n.start.0 >= hi {
                    break;
                }
                if self.active.len() == self.active.capacity() {
                    self.dropped += 1;
                    continue;
                }
                let id = note_id(slot.id, n.id, k, p.seq);
                let at = offset_of(MusicalTime(base + n.start.0));
                let kind = EventKind::NoteOn {
                    note_id: id,
                    key: n.key,
                    velocity: n.velocity,
                };
                if plan.push_event_at(node, Event { offset: at, kind }) {
                    self.active.push(ActiveNote {
                        target,
                        slot: slot.id,
                        id,
                        key: n.key,
                        end: MusicalTime(base + n.end.0),
                        on_offset: Some(at),
                    });
                } else {
                    self.dropped += 1;
                }
            }
            k += 1;
        }
    }

    /// Writes each track's state for the UI.
    pub(crate) fn publish(&self, transport_playing: bool) {
        let Some(tab) = &self.table else { return };
        for t in &tab.tracks {
            let s = &t.status;
            let playing = t.state.playing;
            s.playing
                .store(playing.map_or(0, |p| p.slot), Ordering::Relaxed);
            s.queued.store(
                t.state
                    .queued
                    .map_or(0, |q| q.slot.unwrap_or(LaunchStatus::STOP)),
                Ordering::Relaxed,
            );
            let position = match playing {
                Some(p) if transport_playing => t
                    .slot(p.slot)
                    .filter(|(_, s)| s.length.0 > 0)
                    .map_or(0, |(_, s)| {
                        (self.clock.0 - p.start.0).rem_euclid(s.length.0)
                    }),
                _ => 0,
            };
            s.position_ticks.store(position, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launches_wait_for_the_next_grid_line() {
        let bar = MusicalTime::beats(4);
        assert_eq!(next_multiple(MusicalTime::ZERO, bar), MusicalTime::ZERO);
        assert_eq!(next_multiple(MusicalTime(1), bar), bar);
        assert_eq!(next_multiple(bar, bar), bar);
        assert_eq!(
            next_multiple(MusicalTime::beats(5), MusicalTime::ZERO),
            MusicalTime::beats(5)
        );
    }

    #[test]
    fn random_choices_are_uniform_enough() {
        let mut l = ClipLauncher::new();
        let mut counts = [0usize; 3];
        for _ in 0..30_000 {
            counts[l.random(3)] += 1;
        }
        assert!(
            counts.iter().all(|c| (9_000..11_000).contains(c)),
            "{counts:?}"
        );
        let hits = (0..10_000).filter(|_| l.chance(0.25)).count();
        assert!((2_200..2_800).contains(&hits), "{hits}");
    }
}
