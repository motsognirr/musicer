//! The audio-thread side of the engine.

use crate::launcher::ClipLauncher;
use crate::plan::RenderPlan;
use crate::sequence::{Segment, Sequencer, Sequences};
use crate::{EngineMsg, MAX_ARMED, TimeMaps};
use musicer_core::gc::GcSender;
use musicer_dsp::DenormalGuard;
use musicer_engine_api::{
    AudioBuffer, AudioCallback, EngineStatus, Event, EventKind, LiveEvent, LiveReceiver, MAX_BLOCK,
    NodeKey, TransportInfo,
};
use musicer_time::{MusicalTime, TempoMap, TimeSignature, TimeSignatureMap};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// Messages handled per cycle at most, to bound the work.
const MAX_MESSAGES_PER_CYCLE: usize = 1024;
const MAX_LIVE_NOTES: usize = 256;
const MAX_PENDING: usize = 8192;

#[derive(Clone, Copy, Debug)]
struct LiveNote {
    key: u8,
    id: u32,
    target: NodeKey,
}

#[derive(Clone, Copy, Debug)]
struct LoopState {
    enabled: bool,
    start: MusicalTime,
    end: MusicalTime,
    start_sample: i64,
    end_sample: i64,
}

pub struct EngineAudio {
    rx: rtrb::Consumer<EngineMsg>,
    live_rx: LiveReceiver,
    gc: GcSender,
    status: Arc<EngineStatus>,
    sample_rate: f64,

    plan: Option<Box<RenderPlan>>,
    sequences: Option<Box<Sequences>>,
    time: Box<TimeMaps>,
    sequencer: Sequencer,
    launcher: ClipLauncher,

    playing: bool,
    sample_pos: i64,
    /// Release timeline notes at the next block (stop, locate).
    release_pending: bool,
    /// Release grid notes at the next block (stop).
    launcher_release_pending: bool,
    loop_: LoopState,
    metronome: bool,

    armed: [Option<NodeKey>; MAX_ARMED],
    sustain_targets: [Option<NodeKey>; MAX_ARMED],
    live_notes: Vec<LiveNote>,
    next_live_id: u32,
    /// Events for the next block (parameter changes, live notes).
    pending: Vec<(NodeKey, Event)>,
    final_mix: AudioBuffer,
}

impl EngineAudio {
    pub(crate) fn new(
        sample_rate: f64,
        rx: rtrb::Consumer<EngineMsg>,
        live_rx: LiveReceiver,
        gc: GcSender,
        status: Arc<EngineStatus>,
    ) -> Self {
        let time = Box::new(TimeMaps {
            tempo: TempoMap::constant(120.0).expect("valid default tempo"),
            signature: TimeSignatureMap::constant(TimeSignature::FOUR_FOUR),
        });
        Self {
            rx,
            live_rx,
            gc,
            status,
            sample_rate,
            plan: None,
            sequences: None,
            time,
            sequencer: Sequencer::new(),
            launcher: ClipLauncher::new(),
            playing: false,
            sample_pos: 0,
            release_pending: false,
            launcher_release_pending: false,
            loop_: LoopState {
                enabled: false,
                start: MusicalTime::ZERO,
                end: MusicalTime::beats(16),
                start_sample: 0,
                end_sample: 0,
            },
            metronome: false,
            armed: [None; MAX_ARMED],
            sustain_targets: [None; MAX_ARMED],
            live_notes: Vec::with_capacity(MAX_LIVE_NOTES),
            next_live_id: 0,
            pending: Vec::with_capacity(MAX_PENDING),
            final_mix: AudioBuffer::new(2, MAX_BLOCK),
        }
    }

    fn push_pending(&mut self, node: NodeKey, event: Event) {
        if self.pending.len() < self.pending.capacity() {
            self.pending.push((node, event));
        } else {
            self.status.dropped_events.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn update_loop_samples(&mut self) {
        let sr = self.sample_rate;
        self.loop_.start_sample = self.time.tempo.sample_at(self.loop_.start, sr).0;
        self.loop_.end_sample = self.time.tempo.sample_at(self.loop_.end, sr).0;
    }

    fn drain_messages(&mut self) {
        for _ in 0..MAX_MESSAGES_PER_CYCLE {
            let Ok(msg) = self.rx.pop() else { break };
            match msg {
                EngineMsg::Plan(mut new) => {
                    if let Some(mut old) = self.plan.take() {
                        new.take_processors_from(&mut old);
                        self.gc.retire(old);
                    }
                    self.sequencer.retain_targets(&new);
                    self.launcher.retain_targets(&new);
                    self.live_notes.retain(|l| new.find(l.target).is_some());
                    self.plan = Some(new);
                }
                EngineMsg::Sequences(s) => {
                    if let Some(old) = self.sequences.replace(s) {
                        self.gc.retire(old);
                    }
                }
                EngineMsg::Launcher(l) => {
                    if let Some(old) = self.launcher.swap(l) {
                        self.gc.retire(old);
                    }
                }
                EngineMsg::Launch {
                    track,
                    slot,
                    quantize,
                } => self.launcher.launch(track, slot, quantize, self.playing),
                EngineMsg::TimeMaps(t) => {
                    let sr = self.sample_rate;
                    let at = self
                        .time
                        .tempo
                        .musical_at_sample(self.sample_pos as f64, sr);
                    let old = std::mem::replace(&mut self.time, t);
                    self.gc.retire(old);
                    self.sample_pos = self.time.tempo.sample_at(at, sr).0;
                    self.update_loop_samples();
                }
                EngineMsg::Param { node, index, value } => {
                    self.push_pending(
                        node,
                        Event {
                            offset: 0,
                            kind: EventKind::Param { index, value },
                        },
                    );
                }
                EngineMsg::SetLoop {
                    enabled,
                    start,
                    end,
                } => {
                    self.loop_.enabled = enabled;
                    self.loop_.start = start;
                    self.loop_.end = end;
                    self.update_loop_samples();
                }
                EngineMsg::Play => {
                    if !self.playing {
                        let at = self
                            .time
                            .tempo
                            .musical_at_sample(self.sample_pos as f64, self.sample_rate);
                        self.launcher.on_play(at);
                    }
                    self.playing = true;
                }
                EngineMsg::Stop => {
                    if !self.playing {
                        self.sample_pos = 0;
                    }
                    self.playing = false;
                    self.release_pending = true;
                    self.launcher.on_stop();
                    self.launcher_release_pending = true;
                }
                EngineMsg::Locate(t) => {
                    self.sample_pos = self.time.tempo.sample_at(t, self.sample_rate).0;
                    self.release_pending = true;
                }
                EngineMsg::SetMetronome(on) => self.metronome = on,
                EngineMsg::SetArmed(armed) => self.armed = armed,
            }
        }
    }

    fn drain_live(&mut self) {
        while let Some(ev) = self.live_rx.pop() {
            match ev {
                LiveEvent::NoteOn { key, velocity, .. } => {
                    self.next_live_id = self.next_live_id.wrapping_add(1);
                    // High bit marks live notes so they never collide with
                    // sequenced note IDs.
                    let id = self.next_live_id | 0x8000_0000;
                    for target in self.armed.into_iter().flatten() {
                        if self.live_notes.len() == self.live_notes.capacity() {
                            self.status.dropped_events.fetch_add(1, Ordering::Relaxed);
                            break;
                        }
                        self.live_notes.push(LiveNote { key, id, target });
                        let kind = EventKind::NoteOn {
                            note_id: id,
                            key,
                            velocity,
                        };
                        self.push_pending(target, Event { offset: 0, kind });
                    }
                }
                LiveEvent::NoteOff { key, .. } => {
                    let mut i = 0;
                    while i < self.live_notes.len() {
                        let n = self.live_notes[i];
                        if n.key == key {
                            let kind = EventKind::NoteOff { note_id: n.id, key };
                            self.push_pending(n.target, Event { offset: 0, kind });
                            self.live_notes.swap_remove(i);
                        } else {
                            i += 1;
                        }
                    }
                }
                LiveEvent::Sustain { on, .. } => {
                    if on {
                        self.sustain_targets = self.armed;
                    }
                    for target in self.sustain_targets.into_iter().flatten() {
                        self.push_pending(
                            target,
                            Event {
                                offset: 0,
                                kind: EventKind::sustain(on),
                            },
                        );
                    }
                    if !on {
                        self.sustain_targets = [None; MAX_ARMED];
                    }
                }
                LiveEvent::AllNotesOff => {
                    while let Some(n) = self.live_notes.pop() {
                        let kind = EventKind::NoteOff {
                            note_id: n.id,
                            key: n.key,
                        };
                        self.push_pending(n.target, Event { offset: 0, kind });
                    }
                    for target in self.sustain_targets.into_iter().flatten() {
                        self.push_pending(
                            target,
                            Event {
                                offset: 0,
                                kind: EventKind::sustain(false),
                            },
                        );
                    }
                    self.sustain_targets = [None; MAX_ARMED];
                }
            }
        }
    }

    fn block(&mut self, frames: usize) {
        self.final_mix.clear(frames);
        let sr = self.sample_rate;
        let info = TransportInfo {
            playing: self.playing,
            bpm: self.time.tempo.bpm_at(
                self.time
                    .tempo
                    .musical_at_sample(self.sample_pos as f64, sr),
            ),
            position: self
                .time
                .tempo
                .musical_at_sample(self.sample_pos as f64, sr),
            sample_position: self.sample_pos,
            sample_rate: sr,
        };
        let Some(plan) = self.plan.as_deref_mut() else {
            self.pending.clear();
            if self.playing {
                self.sample_pos += frames as i64;
            }
            self.launcher.publish(self.playing);
            return;
        };
        for (node, event) in self.pending.drain(..) {
            if !plan.push_event(node, event) {
                self.status.dropped_events.fetch_add(1, Ordering::Relaxed);
            }
        }
        if self.release_pending {
            self.sequencer.release_all(plan, 0);
            self.release_pending = false;
        }
        if self.launcher_release_pending {
            self.launcher.release_all(plan, 0);
            self.launcher_release_pending = false;
        }
        self.sequencer.begin_block();
        self.launcher.begin_block();
        if self.playing {
            Self::sequence(
                plan,
                &mut self.sequencer,
                &mut self.launcher,
                self.sequences.as_deref(),
                &self.time,
                &mut self.sample_pos,
                &self.loop_,
                self.metronome,
                sr,
                frames as u32,
            );
        }
        let failures = plan.run(frames, &info);
        if failures > 0 {
            self.status
                .failed_nodes
                .fetch_add(failures, Ordering::Relaxed);
        }
        plan.mix_outputs_into(&mut self.final_mix, frames);
        plan.clear_events();
        self.launcher.publish(self.playing);
    }

    /// Emits events for one block of playback, splitting it at loop wraps.
    #[allow(clippy::too_many_arguments)]
    fn sequence(
        plan: &mut RenderPlan,
        sequencer: &mut Sequencer,
        launcher: &mut ClipLauncher,
        sequences: Option<&Sequences>,
        time: &TimeMaps,
        sample_pos: &mut i64,
        lp: &LoopState,
        metronome: bool,
        sr: f64,
        frames: u32,
    ) {
        let looping = lp.enabled && lp.end_sample > lp.start_sample;
        let mut offset = 0u32;
        while offset < frames {
            let remaining = frames - offset;
            let mut len = remaining;
            let mut wraps = false;
            if looping {
                if *sample_pos >= lp.end_sample {
                    *sample_pos = lp.start_sample;
                    sequencer.release_all(plan, offset);
                }
                let to_end = (lp.end_sample - *sample_pos) as u64;
                if to_end <= remaining as u64 {
                    len = to_end as u32;
                    wraps = true;
                }
            }
            if len > 0 {
                let from = if looping && *sample_pos == lp.start_sample {
                    lp.start
                } else {
                    time.tempo.musical_at_sample(*sample_pos as f64, sr)
                };
                let to = if wraps {
                    lp.end
                } else {
                    time.tempo
                        .musical_at_sample((*sample_pos + len as i64) as f64, sr)
                };
                let seg = Segment {
                    start_sample: *sample_pos,
                    offset,
                    len,
                    from,
                    to,
                };
                launcher.segment(plan, time, sr, &seg);
                sequencer.segment(plan, sequences, time, sr, &seg, metronome, &|t| {
                    launcher.owns(t)
                });
            }
            offset += len;
            *sample_pos += len as i64;
            if wraps {
                *sample_pos = lp.start_sample;
                sequencer.release_all(plan, offset.min(frames - 1));
            }
        }
    }

    fn process_inner(&mut self, outputs: &mut [&mut [f32]]) {
        let started = Instant::now();
        let _ftz = DenormalGuard::new();
        let frames = outputs.first().map_or(0, |o| o.len());
        self.drain_messages();
        self.drain_live();
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(MAX_BLOCK);
            self.block(n);
            let channels = self.final_mix.num_channels();
            for (ch, out) in outputs.iter_mut().enumerate() {
                let src = self.final_mix.channel(ch.min(channels - 1));
                out[done..done + n].copy_from_slice(&src[..n]);
            }
            done += n;
        }
        let s = &self.status;
        if frames > 0 {
            let period = frames as f64 / self.sample_rate;
            s.set_dsp_load((started.elapsed().as_secs_f64() / period) as f32);
            s.buffer_size.store(frames as u32, Ordering::Relaxed);
            s.frames_processed
                .fetch_add(frames as u64, Ordering::Relaxed);
        }
        let position = self
            .time
            .tempo
            .musical_at_sample(self.sample_pos as f64, self.sample_rate);
        s.playing.store(self.playing, Ordering::Relaxed);
        s.sample_position.store(self.sample_pos, Ordering::Relaxed);
        s.position_ticks.store(position.0, Ordering::Relaxed);
        let dropped = self.sequencer.dropped + self.launcher.dropped;
        if dropped > 0 {
            s.dropped_events.fetch_add(dropped, Ordering::Relaxed);
            self.sequencer.dropped = 0;
            self.launcher.dropped = 0;
        }
    }

    /// Number of sequenced notes currently sounding (for tests and diagnostics).
    pub fn active_notes(&self) -> usize {
        self.sequencer.active_count()
    }

    /// Number of grid-clip notes currently sounding.
    pub fn active_clip_notes(&self) -> usize {
        self.launcher.active_count()
    }
}

impl AudioCallback for EngineAudio {
    fn process(&mut self, outputs: &mut [&mut [f32]]) {
        // In debug builds with the checking allocator installed, any
        // allocation in here aborts (spec §9.2).
        assert_no_alloc::assert_no_alloc(|| self.process_inner(outputs));
    }
}
