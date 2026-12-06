//! Document → engine compilation (spec §8.6.1, §8.6.3).
//!
//! The compiler remembers the last document it compiled and sends only
//! what changed:
//!
//! | Change                         | Message                          |
//! |--------------------------------|----------------------------------|
//! | parameter or mixer value       | `Param` (no recompilation)       |
//! | notes or clip placement        | `Sequences`                      |
//! | grid cells or their clips      | `Launcher`                       |
//! | tempo or time signature        | `TimeMaps`                       |
//! | loop region                    | `SetLoop`                        |
//! | tracks, devices or routing     | `Plan`, with processors carried  |

use musicer_engine::internal::{Metronome, TrackMixer};
use musicer_engine::{
    ClipNote, EngineMsg, Follow, FollowTarget, Launcher, LauncherSlot, LauncherTrack, Node,
    RenderPlan, SeqNote, Sequences, TimeMaps, TrackSequence,
};
use musicer_engine_api::{
    DeviceRole, LaunchStatus, MAX_BLOCK, MeterSlot, NodeKey, ProcessConfig, Processor,
};
use musicer_model::{
    ClipContent, Device, DeviceKind, Document, FollowKind, MixerState, Track, TrackId,
};
use musicer_time::MusicalTime;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What the UI reads from the engine: meters per track and for the
/// master, and each track's sketch-grid state.
#[derive(Clone, Debug, Default)]
pub struct MeterMap {
    pub tracks: BTreeMap<TrackId, Arc<MeterSlot>>,
    pub master: Arc<MeterSlot>,
    pub launch: BTreeMap<TrackId, Arc<LaunchStatus>>,
}

/// The node key of a document device.
pub fn device_key(id: musicer_model::DeviceId) -> NodeKey {
    NodeKey::Device(id.0)
}

/// The instrument node that receives a track's notes: its first enabled
/// instrument, if any.
pub fn instrument_key(doc: &Document, track: &Track) -> Option<NodeKey> {
    track
        .chain
        .iter()
        .find(|d| {
            doc.device(**d)
                .is_some_and(|dev| dev.enabled && is_instrument(dev))
        })
        .map(|d| device_key(*d))
}

fn is_instrument(dev: &Device) -> bool {
    let DeviceKind::Builtin { type_id, .. } = &dev.kind;
    musicer_devices::descriptor(type_id).is_some_and(|d| d.role == DeviceRole::Instrument)
}

/// A device slot in the graph: identity, type and whether it is enabled.
type DeviceShape = (musicer_model::DeviceId, DeviceKind, bool);

/// Shape of the processing graph. A change here needs a new plan.
#[derive(Clone, PartialEq, Debug)]
struct GraphShape {
    tracks: Vec<(TrackId, Vec<DeviceShape>)>,
    master: Vec<DeviceShape>,
}

impl GraphShape {
    fn of(doc: &Document) -> Self {
        let chain = |ids: &[musicer_model::DeviceId]| {
            ids.iter()
                .filter_map(|d| doc.device(*d))
                .map(|d| (d.id, d.kind.clone(), d.enabled))
                .collect()
        };
        Self {
            tracks: doc.tracks.iter().map(|t| (t.id, chain(&t.chain))).collect(),
            master: chain(&doc.master_chain),
        }
    }
}

pub struct Compiler {
    config: ProcessConfig,
    prev: Option<Arc<Document>>,
    prev_shape: Option<GraphShape>,
    /// Keys of the nodes in the last plan sent.
    live_nodes: BTreeSet<NodeKey>,
    meters: MeterMap,
    generation: u64,
}

pub struct Compiled {
    pub messages: Vec<EngineMsg>,
    /// Set when the meters changed (a new plan was built).
    pub meters: Option<MeterMap>,
}

impl Compiler {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            config: ProcessConfig {
                sample_rate,
                max_block: MAX_BLOCK,
            },
            prev: None,
            prev_shape: None,
            live_nodes: BTreeSet::new(),
            meters: MeterMap::default(),
            generation: 0,
        }
    }

    pub fn compile(&mut self, doc: &Arc<Document>) -> Compiled {
        let mut messages = Vec::new();
        let shape = GraphShape::of(doc);
        let prev = self.prev.take();
        let new_plan = self.prev_shape.as_ref() != Some(&shape);
        let mut meters = None;
        if new_plan {
            messages.push(EngineMsg::Plan(self.build_plan(doc)));
            meters = Some(self.meters.clone());
        }

        let time_changed = prev
            .as_ref()
            .is_none_or(|p| !Arc::ptr_eq(&p.time, &doc.time) && p.time != doc.time);
        if time_changed {
            messages.push(EngineMsg::TimeMaps(Box::new(TimeMaps {
                tempo: doc.time.tempo.clone(),
                signature: doc.time.signature.clone(),
            })));
        }
        if prev
            .as_ref()
            .is_none_or(|p| p.loop_region != doc.loop_region)
        {
            let l = doc.loop_region;
            messages.push(EngineMsg::SetLoop {
                enabled: l.enabled,
                start: l.start,
                end: l.end,
            });
        }
        if new_plan || prev.as_ref().is_none_or(|p| sequences_changed(p, doc)) {
            messages.push(EngineMsg::Sequences(Box::new(build_sequences(doc))));
        }
        if new_plan || prev.as_ref().is_none_or(|p| launcher_changed(p, doc)) {
            let (launcher, statuses_changed) = self.build_launcher(doc);
            messages.push(EngineMsg::Launcher(Box::new(launcher)));
            if statuses_changed {
                meters = Some(self.meters.clone());
            }
        }
        if let Some(p) = &prev {
            param_diffs(p, doc, &mut messages);
        }

        self.prev = Some(doc.clone());
        self.prev_shape = Some(shape);
        Compiled { messages, meters }
    }

    /// Forgets everything: the next compile builds all processors anew
    /// (e.g. after a sample-rate change).
    pub fn reset(&mut self, sample_rate: f64) {
        *self = Self::new(sample_rate);
    }

    fn new_processor(&self, device: &Device) -> Option<Box<dyn Processor>> {
        let DeviceKind::Builtin { type_id, .. } = &device.kind;
        let Some(desc) = musicer_devices::descriptor(type_id) else {
            tracing::warn!("unknown device type {type_id}; it will be silent");
            return None;
        };
        let mut p = musicer_devices::create(type_id)?;
        p.activate(&self.config);
        for (key, value) in &device.params {
            if let Some(i) = desc.param_index(key) {
                p.set_param(i as u32, *value);
            }
        }
        Some(p)
    }

    fn mixer(&self, meter: Arc<MeterSlot>, m: &MixerState, audible: bool) -> Box<dyn Processor> {
        let mut p = TrackMixer::new(meter, m.volume_db, m.pan, !audible);
        p.activate(&self.config);
        Box::new(p)
    }

    /// Appends a chain's enabled devices, each fed by the one before; the
    /// first is fed by `inputs`. Returns the inputs of what follows.
    fn chain_nodes(
        &self,
        doc: &Document,
        chain: &[musicer_model::DeviceId],
        inputs: Vec<usize>,
        nodes: &mut Vec<Node>,
    ) -> Vec<usize> {
        let mut inputs = inputs;
        for dev_id in chain {
            let Some(dev) = doc.device(*dev_id).filter(|d| d.enabled) else {
                continue;
            };
            let key = device_key(dev.id);
            let node = if self.live_nodes.contains(&key) {
                Node::carried(key, inputs.clone())
            } else {
                match self.new_processor(dev) {
                    Some(p) => Node::new(key, p, inputs.clone()),
                    None => continue,
                }
            };
            nodes.push(node);
            inputs = vec![nodes.len() - 1];
        }
        inputs
    }

    fn build_plan(&mut self, doc: &Document) -> Box<RenderPlan> {
        let mut nodes: Vec<Node> = Vec::new();
        let mut track_outputs = Vec::new();
        let mut meters = MeterMap {
            tracks: BTreeMap::new(),
            master: self.meters.master.clone(),
            launch: std::mem::take(&mut self.meters.launch),
        };
        let carried = |key: NodeKey, live: &BTreeSet<NodeKey>| live.contains(&key);

        for track in &doc.tracks {
            let prev = self.chain_nodes(doc, &track.chain, Vec::new(), &mut nodes);
            let key = NodeKey::TrackMixer(track.id.0);
            let meter = self
                .meters
                .tracks
                .get(&track.id)
                .cloned()
                .unwrap_or_default();
            meters.tracks.insert(track.id, meter.clone());
            let node = if carried(key, &self.live_nodes) {
                Node::carried(key, prev)
            } else {
                Node::new(
                    key,
                    self.mixer(meter, &track.mixer, doc.track_audible(track)),
                    prev,
                )
            };
            nodes.push(node);
            track_outputs.push(nodes.len() - 1);
        }

        let master_in = self.chain_nodes(doc, &doc.master_chain, track_outputs, &mut nodes);
        let master = if carried(NodeKey::Master, &self.live_nodes) {
            Node::carried(NodeKey::Master, master_in)
        } else {
            Node::new(
                NodeKey::Master,
                self.mixer(meters.master.clone(), &doc.master, true),
                master_in,
            )
        };
        nodes.push(master);
        let metronome = if carried(NodeKey::Metronome, &self.live_nodes) {
            Node::carried(NodeKey::Metronome, vec![])
        } else {
            let mut m = Metronome::new();
            m.activate(&self.config);
            Node::new(NodeKey::Metronome, Box::new(m), vec![])
        };
        nodes.push(metronome);

        self.generation += 1;
        let plan = RenderPlan::new(nodes, self.generation).expect("compiler builds valid plans");
        self.live_nodes = plan.keys().collect();
        self.meters = meters;
        Box::new(plan)
    }
}

impl Compiler {
    /// The grid as the engine plays it. Returns whether the set of status
    /// slots changed (tracks added or removed).
    fn build_launcher(&mut self, doc: &Document) -> (Launcher, bool) {
        let mut statuses = BTreeMap::new();
        let mut tracks = Vec::new();
        for track in &doc.tracks {
            let status = self
                .meters
                .launch
                .get(&track.id)
                .cloned()
                .unwrap_or_default();
            statuses.insert(track.id, status.clone());
            let slots = track
                .slots
                .iter()
                .map(|s| {
                    let s = s.as_ref()?;
                    let clip = doc.clip(s.clip)?;
                    let ClipContent::Notes(notes) = &clip.content;
                    let notes = notes
                        .iter()
                        .filter(|n| {
                            !n.muted && n.start < clip.length && n.start >= MusicalTime::ZERO
                        })
                        .map(|n| ClipNote {
                            start: n.start,
                            end: n.end().min(clip.length),
                            key: n.pitch,
                            velocity: n.velocity,
                            id: n.id.0,
                        })
                        .collect();
                    let follow = s.launch.follow.map(|f| Follow {
                        target: match f.action {
                            FollowKind::Next => FollowTarget::Next,
                            FollowKind::Previous => FollowTarget::Previous,
                            FollowKind::First => FollowTarget::First,
                            FollowKind::Random => FollowTarget::Other,
                            FollowKind::Any => FollowTarget::Any,
                            FollowKind::Stop => FollowTarget::Stop,
                        },
                        after_loops: f.after_loops.max(1),
                        chance: f.chance.clamp(0.0, 1.0),
                    });
                    Some(LauncherSlot {
                        id: s.id.0,
                        length: clip.length,
                        notes,
                        follow,
                    })
                })
                .collect();
            tracks.push(LauncherTrack::new(
                track.id.0,
                instrument_key(doc, track),
                slots,
                status,
            ));
        }
        let changed = statuses.len() != self.meters.launch.len()
            || statuses.keys().ne(self.meters.launch.keys());
        self.meters.launch = statuses;
        (Launcher::new(tracks), changed)
    }
}

fn launcher_changed(prev: &Document, doc: &Document) -> bool {
    if prev.tracks.len() != doc.tracks.len() {
        return true;
    }
    let cells_changed = prev.tracks.iter().zip(doc.tracks.iter()).any(|(a, b)| {
        a.id != b.id || a.slots != b.slots || instrument_key(prev, a) != instrument_key(doc, b)
    });
    cells_changed
        || clips_changed(
            prev,
            doc,
            doc.tracks
                .iter()
                .flat_map(|t| t.slots.iter().flatten().map(|s| s.clip)),
        )
}

/// Whether any of `clips` differs between the documents.
fn clips_changed(
    prev: &Document,
    doc: &Document,
    mut clips: impl Iterator<Item = musicer_model::ClipId>,
) -> bool {
    if prev.clips.ptr_eq(&doc.clips) {
        return false;
    }
    clips.any(|id| match (prev.clip(id), doc.clip(id)) {
        (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && a != b,
        (a, b) => a.is_some() != b.is_some(),
    })
}

fn sequences_changed(prev: &Document, doc: &Document) -> bool {
    if prev.tracks.len() != doc.tracks.len() {
        return true;
    }
    let placements_changed = prev
        .tracks
        .iter()
        .zip(doc.tracks.iter())
        .any(|(a, b)| a.id != b.id || a.clips != b.clips || a.chain != b.chain);
    placements_changed
        || clips_changed(
            prev,
            doc,
            doc.tracks
                .iter()
                .flat_map(|t| t.clips.iter().map(|c| c.clip)),
        )
}

/// A note ID that stays the same across recompiles while the note, its
/// placement and its loop iteration stay the same.
fn note_id(instance: u64, note: u64, iteration: i64) -> u32 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for v in [instance, note, iteration as u64] {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
        h ^= h >> 29;
    }
    (h as u32) & 0x7FFF_FFFF // high bit is reserved for live notes
}

pub fn build_sequences(doc: &Document) -> Sequences {
    let mut tracks = Vec::new();
    for track in &doc.tracks {
        let Some(target) = instrument_key(doc, track) else {
            continue;
        };
        let mut notes = Vec::new();
        for inst in &track.clips {
            let Some(clip) = doc.clip(inst.clip) else {
                continue;
            };
            let ClipContent::Notes(content) = &clip.content;
            let inst_end = inst.start + inst.length;
            let iterations = if inst.looped {
                ((inst.offset + inst.length).0 + clip.length.0 - 1) / clip.length.0
            } else {
                1
            };
            for k in 0..iterations {
                let base = inst.start - inst.offset + MusicalTime(clip.length.0 * k);
                for n in content.iter().filter(|n| !n.muted && n.start < clip.length) {
                    let start = base + n.start;
                    if start < inst.start {
                        continue;
                    }
                    if start >= inst_end {
                        break;
                    }
                    notes.push(SeqNote {
                        start,
                        end: (start + n.length).min(inst_end),
                        key: n.pitch,
                        velocity: n.velocity,
                        id: note_id(inst.id.0, n.id.0, k),
                    });
                }
            }
        }
        notes.sort_by_key(|n| (n.start, n.key));
        tracks.push(TrackSequence { target, notes });
    }
    Sequences { tracks }
}

fn mixer_values(doc: &Document, track: &Track) -> (f32, f32, f32) {
    let m = &track.mixer;
    (
        m.volume_db,
        m.pan,
        if doc.track_audible(track) { 0.0 } else { 1.0 },
    )
}

/// Parameter and mixer changes for nodes that exist in both documents.
fn param_diffs(prev: &Document, doc: &Document, out: &mut Vec<EngineMsg>) {
    for (id, dev) in &doc.devices {
        let Some(old) = prev.devices.get(id) else {
            continue;
        };
        if Arc::ptr_eq(old, dev) || old.params == dev.params {
            continue;
        }
        let DeviceKind::Builtin { type_id, .. } = &dev.kind;
        let Some(desc) = musicer_devices::descriptor(type_id) else {
            continue;
        };
        for (i, p) in desc.params.iter().enumerate() {
            let a = old
                .params
                .get(p.key)
                .copied()
                .unwrap_or(p.normalized_default());
            let b = dev
                .params
                .get(p.key)
                .copied()
                .unwrap_or(p.normalized_default());
            if a != b {
                out.push(EngineMsg::Param {
                    node: device_key(*id),
                    index: i as u32,
                    value: b,
                });
            }
        }
    }
    for track in &doc.tracks {
        let Some(old) = prev.track(track.id) else {
            continue;
        };
        let key = NodeKey::TrackMixer(track.id.0);
        mixer_diff(key, mixer_values(prev, old), mixer_values(doc, track), out);
    }
    let master = |d: &Document| (d.master.volume_db, d.master.pan, 0.0);
    mixer_diff(NodeKey::Master, master(prev), master(doc), out);
}

fn mixer_diff(node: NodeKey, a: (f32, f32, f32), b: (f32, f32, f32), out: &mut Vec<EngineMsg>) {
    if a.0 != b.0 {
        out.push(EngineMsg::Param {
            node,
            index: TrackMixer::VOLUME_DB,
            value: b.0,
        });
    }
    if a.1 != b.1 {
        out.push(EngineMsg::Param {
            node,
            index: TrackMixer::PAN,
            value: b.1,
        });
    }
    if a.2 != b.2 {
        out.push(EngineMsg::Param {
            node,
            index: TrackMixer::MUTE,
            value: b.2,
        });
    }
}
