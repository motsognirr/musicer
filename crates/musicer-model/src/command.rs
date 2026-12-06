//! Commands: every change to a [`Document`] (spec §8.5).
//!
//! `apply` is a pure function of the document and the command. Anything a
//! command needs, including the IDs of entities it creates, is inside the
//! command, so commands can be logged and replayed exactly.

use crate::document::*;
use crate::ids::{ClipId, DeviceId, NoteId, TrackId};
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
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CommandError {
    #[error("track not found")]
    TrackNotFound,
    #[error("clip not found")]
    ClipNotFound,
    #[error("device not found")]
    DeviceNotFound,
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
                if doc.track(track.id).is_some()
                    || devices.iter().any(|x| doc.devices.contains_key(&x.id))
                    || clips.iter().any(|x| doc.clips.contains_key(&x.id))
                {
                    return Err(CommandError::DuplicateId);
                }
                let mut d = doc.clone();
                for dev in devices {
                    d.devices.insert(dev.id, Arc::new(dev.clone()));
                }
                for clip in clips {
                    d.clips.insert(clip.id, Arc::new(clip.clone()));
                }
                let index = (*index).min(d.tracks.len());
                d.tracks.insert(index, Arc::new(track.clone()));
                Ok(d)
            }
            Command::RemoveTrack { track } => {
                let idx = doc.track_index(*track).ok_or(CommandError::TrackNotFound)?;
                let mut d = doc.clone();
                let removed = d.tracks.remove(idx);
                for dev in &removed.chain {
                    d.devices.remove(dev);
                }
                for inst in &removed.clips {
                    let used_elsewhere = d
                        .tracks
                        .iter()
                        .any(|t| t.clips.iter().any(|c| c.clip == inst.clip));
                    if !used_elsewhere {
                        d.clips.remove(&inst.clip);
                    }
                }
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
        }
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
