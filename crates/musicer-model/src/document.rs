use crate::ids::{ClipId, ClipInstanceId, DeviceId, NoteId, SceneId, TrackId};
use crate::launch::{LaunchQuantize, Scene, SlotClip};
use musicer_time::{MusicalTime, TempoMap, TimeSignatureMap};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Fader floor: at or below this level a channel is silent.
pub const MIN_DB: f32 = -96.0;
/// Fader ceiling.
pub const MAX_DB: f32 = 6.0;

/// The whole project state. Cheap to clone: every field is shared.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Document {
    pub meta: Arc<ProjectMeta>,
    pub time: Arc<TimeMaps>,
    pub loop_region: LoopRegion,
    pub tracks: imbl::Vector<Arc<Track>>,
    /// Rows of the sketch grid. Every track has one slot per scene.
    #[serde(default)]
    pub scenes: imbl::Vector<Arc<Scene>>,
    /// Launch quantization for clips that don't set their own.
    #[serde(default)]
    pub launch_quantize: LaunchQuantize,
    pub clips: imbl::OrdMap<ClipId, Arc<Clip>>,
    pub devices: imbl::OrdMap<DeviceId, Arc<Device>>,
    pub master: MixerState,
    /// Effects on the sum of all tracks, before the master fader.
    #[serde(default)]
    pub master_chain: Vec<DeviceId>,
}

/// A device chain: a track's, or the master's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ChainRef {
    Track(TrackId),
    Master,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub title: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TimeMaps {
    pub tempo: TempoMap,
    pub signature: TimeSignatureMap,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct LoopRegion {
    pub enabled: bool,
    pub start: MusicalTime,
    pub end: MusicalTime,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TrackKind {
    Instrument,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Track {
    pub id: TrackId,
    pub kind: TrackKind,
    pub name: String,
    pub color: [u8; 3],
    /// Devices in signal order.
    pub chain: Vec<DeviceId>,
    pub mixer: MixerState,
    /// Clip placements on the timeline, sorted by start. A track whose
    /// sketch-grid clip is playing ignores its timeline.
    pub clips: Vec<ClipInstance>,
    /// Sketch-grid cells, one per scene in scene order.
    #[serde(default)]
    pub slots: Vec<Option<SlotClip>>,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct MixerState {
    pub volume_db: f32,
    /// -1 (left) to 1 (right).
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
}

impl Default for MixerState {
    fn default() -> Self {
        Self {
            volume_db: 0.0,
            pan: 0.0,
            mute: false,
            solo: false,
        }
    }
}

/// One placement of clip content on a track's timeline.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ClipInstance {
    pub id: ClipInstanceId,
    pub clip: ClipId,
    pub start: MusicalTime,
    pub length: MusicalTime,
    /// Where in the content playback starts.
    #[serde(default)]
    pub offset: MusicalTime,
    /// Repeat the content to fill `length`.
    pub looped: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: ClipId,
    pub name: String,
    /// Length of the content (the loop length when looped).
    pub length: MusicalTime,
    pub content: ClipContent,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum ClipContent {
    /// Notes sorted by `(start, pitch, id)`.
    Notes(Vec<Note>),
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Note {
    pub id: NoteId,
    pub start: MusicalTime,
    pub length: MusicalTime,
    pub pitch: u8,
    /// 0..=1.
    pub velocity: f32,
    #[serde(default)]
    pub muted: bool,
}

impl Clip {
    /// A copy with new IDs for the clip and its notes.
    pub fn duplicate(&self) -> Clip {
        let mut c = self.clone();
        c.id = ClipId::new();
        let ClipContent::Notes(notes) = &mut c.content;
        for n in notes.iter_mut() {
            n.id = NoteId::new();
        }
        // Notes sort by ID last: new IDs can reorder equal start and pitch.
        notes.sort_by_key(|n| n.sort_key());
        c
    }
}

impl Note {
    pub fn end(&self) -> MusicalTime {
        self.start + self.length
    }

    pub(crate) fn sort_key(&self) -> (MusicalTime, u8, NoteId) {
        (self.start, self.pitch, self.id)
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum DeviceKind {
    Builtin { type_id: String, version: u32 },
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub kind: DeviceKind,
    pub name: String,
    /// Normalized (0..=1) base values by stable parameter key. Missing keys
    /// use the device's default.
    pub params: BTreeMap<String, f32>,
    pub enabled: bool,
}

impl Document {
    pub fn track(&self, id: TrackId) -> Option<&Arc<Track>> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_index(&self, id: TrackId) -> Option<usize> {
        self.tracks.iter().position(|t| t.id == id)
    }

    pub fn clip(&self, id: ClipId) -> Option<&Arc<Clip>> {
        self.clips.get(&id)
    }

    pub fn device(&self, id: DeviceId) -> Option<&Arc<Device>> {
        self.devices.get(&id)
    }

    /// The devices of a chain, in signal order.
    pub fn chain(&self, chain: ChainRef) -> Option<&[DeviceId]> {
        match chain {
            ChainRef::Track(t) => self.track(t).map(|t| t.chain.as_slice()),
            ChainRef::Master => Some(&self.master_chain),
        }
    }

    /// The chain that holds `device`, if any.
    pub fn chain_of(&self, device: DeviceId) -> Option<ChainRef> {
        if self.master_chain.contains(&device) {
            return Some(ChainRef::Master);
        }
        self.tracks
            .iter()
            .find(|t| t.chain.contains(&device))
            .map(|t| ChainRef::Track(t.id))
    }

    pub fn scene_index(&self, id: SceneId) -> Option<usize> {
        self.scenes.iter().position(|s| s.id == id)
    }

    /// The clip in a sketch-grid cell.
    pub fn slot(&self, track: TrackId, scene: SceneId) -> Option<&SlotClip> {
        let i = self.scene_index(scene)?;
        self.track(track)?.slots.get(i)?.as_ref()
    }

    /// Whether a timeline placement or a grid cell refers to `clip`.
    pub fn clip_in_use(&self, clip: ClipId) -> bool {
        self.tracks.iter().any(|t| {
            t.clips.iter().any(|c| c.clip == clip)
                || t.slots.iter().flatten().any(|s| s.clip == clip)
        })
    }

    /// True if any track is soloed.
    pub fn any_solo(&self) -> bool {
        self.tracks.iter().any(|t| t.mixer.solo)
    }

    /// Whether `track` is audible given mute and solo states.
    pub fn track_audible(&self, track: &Track) -> bool {
        !track.mixer.mute && (!self.any_solo() || track.mixer.solo)
    }
}
