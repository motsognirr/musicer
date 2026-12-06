//! Commands: every change to a [`Document`] (spec §8.5).
//!
//! `apply` is a pure function of the document and the command. Anything a
//! command needs, including the IDs of entities it creates, is inside the
//! command, so commands can be logged and replayed exactly.

use crate::document::*;
use crate::ids::{ClipId, DeviceId, NoteId, SceneId, TrackId};
use crate::launch::{LaunchQuantize, LaunchSettings, Scene, SlotClip};
use musicer_time::{MusicalTime, TempoError, TempoMap, TimeSignature, TimeSignatureMap};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Command {
    SetTitle {
        title: String,
    },
    /// Sets the tempo at the start of the song.
    SetTempo {
        bpm: f64,
    },
    SetTimeSignature {
        signature: TimeSignature,
    },
    SetLoop {
        region: LoopRegion,
    },
    /// Inserts a track with its devices and clips at `index` (clamped).
    /// Its slots are padded with empty cells to the number of scenes.
    AddTrack {
        track: Track,
        devices: Vec<Device>,
        clips: Vec<Clip>,
        index: usize,
    },
    /// Removes a track, its devices, and clips no other track uses.
    RemoveTrack {
        track: TrackId,
    },
    RenameTrack {
        track: TrackId,
        name: String,
    },
    SetTrackVolume {
        track: TrackId,
        db: f32,
    },
    SetTrackPan {
        track: TrackId,
        pan: f32,
    },
    SetTrackMute {
        track: TrackId,
        mute: bool,
    },
    SetTrackSolo {
        track: TrackId,
        solo: bool,
    },
    SetMasterVolume {
        db: f32,
    },
    /// Inserts a new device into a chain at `index` (clamped).
    AddDevice {
        chain: ChainRef,
        device: Device,
        index: usize,
    },
    /// Removes a device from whichever chain holds it.
    RemoveDevice {
        device: DeviceId,
    },
    /// Moves a device to `index` (clamped) within its chain.
    MoveDevice {
        device: DeviceId,
        index: usize,
    },
    /// Turns a device on or off. An off device is bypassed.
    SetDeviceEnabled {
        device: DeviceId,
        enabled: bool,
    },
    /// Sets a normalized parameter value.
    SetParam {
        device: DeviceId,
        key: String,
        value: f32,
    },
    AddNote {
        clip: ClipId,
        note: Note,
    },
    RemoveNotes {
        clip: ClipId,
        notes: Vec<NoteId>,
    },
    /// Replaces the note with the same ID (move, resize, change velocity).
    UpdateNote {
        clip: ClipId,
        note: Note,
    },
    SetClipLength {
        clip: ClipId,
        length: MusicalTime,
    },
    RenameClip {
        clip: ClipId,
        name: String,
    },
    /// Inserts a scene at `index` (clamped) with an empty cell on every
    /// track, then puts `slots` into it. `clips` is new content they use.
    AddScene {
        scene: Scene,
        index: usize,
        slots: Vec<(TrackId, SlotClip)>,
        clips: Vec<Clip>,
    },
    /// Removes a scene, its cells, and clips nothing else uses.
    RemoveScene {
        scene: SceneId,
    },
    RenameScene {
        scene: SceneId,
        name: String,
    },
    /// Fills or empties a grid cell. `clip` is new content for `slot`;
    /// without it, `slot` refers to existing content. Content the cell
    /// held before is removed if nothing else uses it.
    SetSlot {
        track: TrackId,
        scene: SceneId,
        slot: Option<SlotClip>,
        clip: Option<Clip>,
    },
    /// Moves a cell's clip to another cell, replacing what was there.
    MoveSlot {
        track: TrackId,
        scene: SceneId,
        to_track: TrackId,
        to_scene: SceneId,
    },
    SetLaunchSettings {
        track: TrackId,
        scene: SceneId,
        launch: LaunchSettings,
    },
    SetLaunchQuantize {
        quantize: LaunchQuantize,
    },
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CommandError {
    #[error("track not found")]
    TrackNotFound,
    #[error("clip not found")]
    ClipNotFound,
    #[error("device not found")]
    DeviceNotFound,
    #[error("scene not found")]
    SceneNotFound,
    #[error("the cell is empty")]
    EmptySlot,
    #[error("note not found")]
    NoteNotFound,
    #[error("an entity with this ID already exists")]
    DuplicateId,
    #[error("invalid tempo: {0}")]
    Tempo(#[from] TempoError),
    #[error("invalid value: {0}")]
    InvalidValue(&'static str),
}

impl Command {
    /// A plain-language label for the history panel.
    pub fn label(&self) -> String {
        match self {
            Command::SetTitle { .. } => "Rename project".into(),
            Command::SetTempo { bpm } => format!("Set tempo to {bpm:.2} BPM"),
            Command::SetTimeSignature { signature } => {
                format!(
                    "Set time signature to {}/{}",
                    signature.numerator, signature.denominator
                )
            }
            Command::SetLoop { .. } => "Change loop".into(),
            Command::AddTrack { track, .. } => format!("Add track \"{}\"", track.name),
            Command::RemoveTrack { .. } => "Remove track".into(),
            Command::RenameTrack { name, .. } => format!("Rename track to \"{name}\""),
            Command::SetTrackVolume { .. } => "Change track volume".into(),
            Command::SetTrackPan { .. } => "Change track pan".into(),
            Command::SetTrackMute { mute: true, .. } => "Mute track".into(),
            Command::SetTrackMute { mute: false, .. } => "Unmute track".into(),
            Command::SetTrackSolo { solo: true, .. } => "Solo track".into(),
            Command::SetTrackSolo { solo: false, .. } => "Unsolo track".into(),
            Command::SetMasterVolume { .. } => "Change master volume".into(),
            Command::AddDevice { device, .. } => format!("Add {}", device.name),
            Command::RemoveDevice { .. } => "Remove device".into(),
            Command::MoveDevice { .. } => "Move device".into(),
            Command::SetDeviceEnabled { enabled: true, .. } => "Turn device on".into(),
            Command::SetDeviceEnabled { enabled: false, .. } => "Turn device off".into(),
            Command::SetParam { key, .. } => format!("Change {key}"),
            Command::AddNote { .. } => "Add note".into(),
            Command::RemoveNotes { notes, .. } if notes.len() == 1 => "Delete note".into(),
            Command::RemoveNotes { notes, .. } => format!("Delete {} notes", notes.len()),
            Command::UpdateNote { .. } => "Edit note".into(),
            Command::SetClipLength { .. } => "Change clip length".into(),
            Command::RenameClip { name, .. } => format!("Rename clip to \"{name}\""),
            Command::AddScene { .. } => "Add scene".into(),
            Command::RemoveScene { .. } => "Delete scene".into(),
            Command::RenameScene { name, .. } => format!("Rename scene to \"{name}\""),
            Command::SetSlot { slot: None, .. } => "Delete clip".into(),
            Command::SetSlot { clip: Some(_), .. } => "Create clip".into(),
            Command::SetSlot { .. } => "Place clip".into(),
            Command::MoveSlot { .. } => "Move clip".into(),
            Command::SetLaunchSettings { .. } => "Change clip launch settings".into(),
            Command::SetLaunchQuantize { quantize } => {
                format!("Set launch quantization to {}", quantize.label())
            }
        }
    }

    pub fn apply(&self, doc: &Document) -> Result<Document, CommandError> {
        match self {
            Command::SetTitle { title } => {
                let mut d = doc.clone();
                d.meta = Arc::new(ProjectMeta {
                    title: title.clone(),
                });
                Ok(d)
            }
            Command::SetTempo { bpm } => {
                let mut points = doc.time.tempo.points().to_vec();
                points[0].bpm = *bpm;
                let tempo = if points.len() == 1 {
                    TempoMap::constant(*bpm)?
                } else {
                    TempoMap::new(points)?
                };
                let mut d = doc.clone();
                d.time = Arc::new(TimeMaps {
                    tempo,
                    signature: doc.time.signature.clone(),
                });
                Ok(d)
            }
            Command::SetTimeSignature { signature } => {
                if !signature.is_valid() {
                    return Err(CommandError::InvalidValue("time signature"));
                }
                let mut d = doc.clone();
                d.time = Arc::new(TimeMaps {
                    tempo: doc.time.tempo.clone(),
                    signature: TimeSignatureMap::constant(*signature),
                });
                Ok(d)
            }
            Command::SetLoop { region } => {
                if region.end <= region.start {
                    return Err(CommandError::InvalidValue(
                        "loop end must be after loop start",
                    ));
                }
                let mut d = doc.clone();
                d.loop_region = *region;
                Ok(d)
            }
            Command::AddTrack {
                track,
                devices,
                clips,
                index,
            } => {
                let mut new_devices = std::collections::HashSet::new();
                let mut new_clips = std::collections::HashSet::new();
                if doc.track(track.id).is_some()
                    || devices
                        .iter()
                        .any(|x| doc.devices.contains_key(&x.id) || !new_devices.insert(x.id))
                    || clips
                        .iter()
                        .any(|x| doc.clips.contains_key(&x.id) || !new_clips.insert(x.id))
                {
                    return Err(CommandError::DuplicateId);
                }
                if track.slots.len() > doc.scenes.len() {
                    return Err(CommandError::InvalidValue("more slots than scenes"));
                }
                let mut d = doc.clone();
                for dev in devices {
                    d.devices.insert(dev.id, Arc::new(dev.clone()));
                }
                for clip in clips {
                    d.clips.insert(clip.id, Arc::new(clip.clone()));
                }
                let mut track = track.clone();
                track.slots.resize(doc.scenes.len(), None);
                check_slot_clips(&d, track.slots.iter().flatten())?;
                let index = (*index).min(d.tracks.len());
                d.tracks.insert(index, Arc::new(track));
                check_unique_slots(&d)?;
                Ok(d)
            }
            Command::RemoveTrack { track } => {
                let idx = doc.track_index(*track).ok_or(CommandError::TrackNotFound)?;
                let mut d = doc.clone();
                let removed = d.tracks.remove(idx);
                for dev in &removed.chain {
                    d.devices.remove(dev);
                }
                let used = removed
                    .clips
                    .iter()
                    .map(|c| c.clip)
                    .chain(removed.slots.iter().flatten().map(|s| s.clip));
                prune_clips(&mut d, used);
                Ok(d)
            }
            Command::RenameTrack { track, name } => {
                update_track(doc, *track, |t| t.name = name.clone())
            }
            Command::SetTrackVolume { track, db } => {
                let db = check_db(*db)?;
                update_track(doc, *track, |t| t.mixer.volume_db = db)
            }
            Command::SetTrackPan { track, pan } => {
                let pan = check_pan(*pan)?;
                update_track(doc, *track, |t| t.mixer.pan = pan)
            }
            Command::SetTrackMute { track, mute } => {
                update_track(doc, *track, |t| t.mixer.mute = *mute)
            }
            Command::SetTrackSolo { track, solo } => {
                update_track(doc, *track, |t| t.mixer.solo = *solo)
            }
            Command::SetMasterVolume { db } => {
                let mut d = doc.clone();
                d.master.volume_db = check_db(*db)?;
                Ok(d)
            }
            Command::AddDevice {
                chain,
                device,
                index,
            } => {
                if doc.devices.contains_key(&device.id) {
                    return Err(CommandError::DuplicateId);
                }
                let mut d = update_chain(doc, *chain, |c| {
                    c.insert((*index).min(c.len()), device.id);
                })?;
                d.devices.insert(device.id, Arc::new(device.clone()));
                Ok(d)
            }
            Command::RemoveDevice { device } => {
                let chain = doc.chain_of(*device).ok_or(CommandError::DeviceNotFound)?;
                let mut d = update_chain(doc, chain, |c| c.retain(|x| x != device))?;
                d.devices.remove(device);
                Ok(d)
            }
            Command::MoveDevice { device, index } => {
                let chain = doc.chain_of(*device).ok_or(CommandError::DeviceNotFound)?;
                update_chain(doc, chain, |c| {
                    c.retain(|x| x != device);
                    c.insert((*index).min(c.len()), *device);
                })
            }
            Command::SetDeviceEnabled { device, enabled } => {
                update_device(doc, *device, |dev| dev.enabled = *enabled)
            }
            Command::SetParam { device, key, value } => {
                if !value.is_finite() {
                    return Err(CommandError::InvalidValue("parameter value"));
                }
                let value = value.clamp(0.0, 1.0);
                update_device(doc, *device, |dev| {
                    dev.params.insert(key.clone(), value);
                })
            }
            Command::AddNote { clip, note } => {
                check_note(note)?;
                update_notes(doc, *clip, |notes| {
                    if notes.iter().any(|n| n.id == note.id) {
                        return Err(CommandError::DuplicateId);
                    }
                    insert_sorted(notes, *note);
                    Ok(())
                })
            }
            Command::RemoveNotes { clip, notes: ids } => update_notes(doc, *clip, |notes| {
                let before = notes.len();
                notes.retain(|n| !ids.contains(&n.id));
                if notes.len() == before {
                    Err(CommandError::NoteNotFound)
                } else {
                    Ok(())
                }
            }),
            Command::UpdateNote { clip, note } => {
                check_note(note)?;
                update_notes(doc, *clip, |notes| {
                    let i = notes
                        .iter()
                        .position(|n| n.id == note.id)
                        .ok_or(CommandError::NoteNotFound)?;
                    notes.remove(i);
                    insert_sorted(notes, *note);
                    Ok(())
                })
            }
            Command::SetClipLength { clip, length } => {
                if length.0 <= 0 {
                    return Err(CommandError::InvalidValue("clip length must be positive"));
                }
                let c = doc.clip(*clip).ok_or(CommandError::ClipNotFound)?;
                let mut c = (**c).clone();
                c.length = *length;
                let mut d = doc.clone();
                d.clips.insert(c.id, Arc::new(c));
                Ok(d)
            }
            Command::RenameClip { clip, name } => {
                let c = doc.clip(*clip).ok_or(CommandError::ClipNotFound)?;
                let mut c = (**c).clone();
                c.name = name.clone();
                let mut d = doc.clone();
                d.clips.insert(c.id, Arc::new(c));
                Ok(d)
            }
            Command::AddScene {
                scene,
                index,
                slots,
                clips,
            } => {
                let mut new_clips = std::collections::HashSet::new();
                if doc.scene_index(scene.id).is_some()
                    || clips
                        .iter()
                        .any(|c| doc.clips.contains_key(&c.id) || !new_clips.insert(c.id))
                {
                    return Err(CommandError::DuplicateId);
                }
                let index = (*index).min(doc.scenes.len());
                let mut d = doc.clone();
                for clip in clips {
                    d.clips.insert(clip.id, Arc::new(clip.clone()));
                }
                check_slot_clips(&d, slots.iter().map(|(_, s)| s))?;
                for (t, _) in slots {
                    if doc.track(*t).is_none() {
                        return Err(CommandError::TrackNotFound);
                    }
                    if slots.iter().filter(|(x, _)| x == t).count() > 1 {
                        return Err(CommandError::InvalidValue("two clips for one cell"));
                    }
                }
                d.scenes.insert(index, Arc::new(scene.clone()));
                for i in 0..d.tracks.len() {
                    let mut t = (*d.tracks[i]).clone();
                    let cell = slots.iter().find(|(x, _)| *x == t.id).map(|(_, s)| *s);
                    t.slots.insert(index, cell);
                    d.tracks.set(i, Arc::new(t));
                }
                check_unique_slots(&d)?;
                Ok(d)
            }
            Command::RemoveScene { scene } => {
                let index = doc.scene_index(*scene).ok_or(CommandError::SceneNotFound)?;
                let mut d = doc.clone();
                d.scenes.remove(index);
                let mut removed = Vec::new();
                for i in 0..d.tracks.len() {
                    let mut t = (*d.tracks[i]).clone();
                    if let Some(s) = t.slots.remove(index) {
                        removed.push(s.clip);
                    }
                    d.tracks.set(i, Arc::new(t));
                }
                prune_clips(&mut d, removed);
                Ok(d)
            }
            Command::RenameScene { scene, name } => {
                let index = doc.scene_index(*scene).ok_or(CommandError::SceneNotFound)?;
                let mut d = doc.clone();
                d.scenes.set(
                    index,
                    Arc::new(Scene {
                        id: *scene,
                        name: name.clone(),
                    }),
                );
                Ok(d)
            }
            Command::SetSlot {
                track,
                scene,
                slot,
                clip,
            } => {
                let index = doc.scene_index(*scene).ok_or(CommandError::SceneNotFound)?;
                let mut d = doc.clone();
                if let Some(c) = clip {
                    if slot.is_none_or(|s| s.clip != c.id) {
                        return Err(CommandError::InvalidValue(
                            "new clip content must belong to the slot",
                        ));
                    }
                    if doc.clips.contains_key(&c.id) {
                        return Err(CommandError::DuplicateId);
                    }
                    d.clips.insert(c.id, Arc::new(c.clone()));
                }
                check_slot_clips(&d, slot.iter())?;
                let mut old = None;
                let mut d = update_track(&d, *track, |t| {
                    old = std::mem::replace(&mut t.slots[index], *slot);
                })?;
                prune_clips(&mut d, old.map(|s| s.clip));
                check_unique_slots(&d)?;
                Ok(d)
            }
            Command::MoveSlot {
                track,
                scene,
                to_track,
                to_scene,
            } => {
                let from = doc.scene_index(*scene).ok_or(CommandError::SceneNotFound)?;
                let to = doc
                    .scene_index(*to_scene)
                    .ok_or(CommandError::SceneNotFound)?;
                if doc.track(*to_track).is_none() {
                    return Err(CommandError::TrackNotFound);
                }
                if track == to_track && from == to {
                    return Ok(doc.clone());
                }
                let mut moved = None;
                let d = update_track(doc, *track, |t| moved = t.slots[from].take())?;
                let moved = moved.ok_or(CommandError::EmptySlot)?;
                let mut old = None;
                let mut d = update_track(&d, *to_track, |t| {
                    old = t.slots[to].replace(moved);
                })?;
                prune_clips(&mut d, old.map(|s| s.clip));
                Ok(d)
            }
            Command::SetLaunchSettings {
                track,
                scene,
                launch,
            } => {
                if let Some(f) = &launch.follow
                    && (f.after_loops == 0 || !(0.0..=1.0).contains(&f.chance))
                {
                    return Err(CommandError::InvalidValue("follow action"));
                }
                let index = doc.scene_index(*scene).ok_or(CommandError::SceneNotFound)?;
                let mut result = Ok(());
                let d = update_track(doc, *track, |t| match &mut t.slots[index] {
                    Some(s) => s.launch = *launch,
                    None => result = Err(CommandError::EmptySlot),
                })?;
                result.map(|_| d)
            }
            Command::SetLaunchQuantize { quantize } => {
                let mut d = doc.clone();
                d.launch_quantize = *quantize;
                Ok(d)
            }
        }
    }
}

/// Removes each of `clips` that nothing refers to any more.
fn prune_clips(doc: &mut Document, clips: impl IntoIterator<Item = ClipId>) {
    for clip in clips {
        if !doc.clip_in_use(clip) {
            doc.clips.remove(&clip);
        }
    }
}

fn check_slot_clips<'a>(
    doc: &Document,
    mut slots: impl Iterator<Item = &'a SlotClip>,
) -> Result<(), CommandError> {
    if slots.any(|s| !doc.clips.contains_key(&s.clip)) {
        Err(CommandError::ClipNotFound)
    } else {
        Ok(())
    }
}

/// Grid clip IDs are unique across the document: the launcher finds cells
/// by them.
fn check_unique_slots(doc: &Document) -> Result<(), CommandError> {
    let mut seen = std::collections::HashSet::new();
    let unique = doc
        .tracks
        .iter()
        .flat_map(|t| t.slots.iter().flatten())
        .all(|s| seen.insert(s.id));
    if unique {
        Ok(())
    } else {
        Err(CommandError::DuplicateId)
    }
}

fn check_db(db: f32) -> Result<f32, CommandError> {
    if db.is_nan() {
        return Err(CommandError::InvalidValue("volume"));
    }
    Ok(db.clamp(MIN_DB, MAX_DB))
}

fn check_pan(pan: f32) -> Result<f32, CommandError> {
    if pan.is_nan() {
        return Err(CommandError::InvalidValue("pan"));
    }
    Ok(pan.clamp(-1.0, 1.0))
}

fn check_note(note: &Note) -> Result<(), CommandError> {
    if note.pitch > 127 {
        return Err(CommandError::InvalidValue("pitch must be 0–127"));
    }
    if note.length.0 <= 0 {
        return Err(CommandError::InvalidValue("note length must be positive"));
    }
    if !(0.0..=1.0).contains(&note.velocity) {
        return Err(CommandError::InvalidValue("velocity must be 0–1"));
    }
    Ok(())
}

fn insert_sorted(notes: &mut Vec<Note>, note: Note) {
    let i = notes.partition_point(|n| n.sort_key() < note.sort_key());
    notes.insert(i, note);
}

fn update_track(
    doc: &Document,
    id: TrackId,
    f: impl FnOnce(&mut Track),
) -> Result<Document, CommandError> {
    let idx = doc.track_index(id).ok_or(CommandError::TrackNotFound)?;
    let mut track = (*doc.tracks[idx]).clone();
    f(&mut track);
    let mut d = doc.clone();
    d.tracks.set(idx, Arc::new(track));
    Ok(d)
}

fn update_chain(
    doc: &Document,
    chain: ChainRef,
    f: impl FnOnce(&mut Vec<DeviceId>),
) -> Result<Document, CommandError> {
    match chain {
        ChainRef::Track(t) => update_track(doc, t, |t| f(&mut t.chain)),
        ChainRef::Master => {
            let mut d = doc.clone();
            f(&mut d.master_chain);
            Ok(d)
        }
    }
}

fn update_device(
    doc: &Document,
    id: DeviceId,
    f: impl FnOnce(&mut Device),
) -> Result<Document, CommandError> {
    let mut dev = (**doc.device(id).ok_or(CommandError::DeviceNotFound)?).clone();
    f(&mut dev);
    let mut d = doc.clone();
    d.devices.insert(id, Arc::new(dev));
    Ok(d)
}

fn update_notes(
    doc: &Document,
    id: ClipId,
    f: impl FnOnce(&mut Vec<Note>) -> Result<(), CommandError>,
) -> Result<Document, CommandError> {
    let mut clip = (**doc.clip(id).ok_or(CommandError::ClipNotFound)?).clone();
    let ClipContent::Notes(notes) = &mut clip.content;
    f(notes)?;
    let mut d = doc.clone();
    d.clips.insert(id, Arc::new(clip));
    Ok(d)
}
