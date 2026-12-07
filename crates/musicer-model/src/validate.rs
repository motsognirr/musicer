//! Document invariants. Debug builds check them after every command.

use crate::document::{ClipContent, Document};
use std::collections::HashSet;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ValidationError {
    #[error("duplicate track ID {0:016x}")]
    DuplicateTrack(u64),
    #[error("track {track:016x} references missing device {device:016x}")]
    MissingDevice { track: u64, device: u64 },
    #[error("the master chain references missing device {0:016x}")]
    MissingMasterDevice(u64),
    #[error("device {0:016x} is used by more than one chain")]
    SharedDevice(u64),
    #[error("track {track:016x} references missing clip {clip:016x}")]
    MissingClip { track: u64, clip: u64 },
    #[error("clip instances on track {0:016x} are not sorted by start")]
    UnsortedInstances(u64),
    #[error("clip instance {0:016x} has a non-positive length")]
    BadInstanceLength(u64),
    #[error("clip {0:016x} has a non-positive length")]
    BadClipLength(u64),
    #[error("notes in clip {0:016x} are not sorted")]
    UnsortedNotes(u64),
    #[error("note {note:016x} in clip {clip:016x} is invalid")]
    BadNote { clip: u64, note: u64 },
    #[error("duplicate scene ID {0:016x}")]
    DuplicateScene(u64),
    #[error("track {0:016x} does not have one slot per scene")]
    SlotCount(u64),
    #[error("a follow action on track {0:016x} is invalid")]
    BadFollow(u64),
    #[error("duplicate grid clip ID {0:016x}")]
    DuplicateSlot(u64),
    #[error("map key does not match the entity's own ID")]
    KeyMismatch,
    #[error("loop end must be after loop start")]
    BadLoop,
    #[error("mixer value out of range")]
    BadMixer,
    #[error("parameter {0} is not a normalized value")]
    BadParam(String),
}

impl Document {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let mut track_ids = HashSet::new();
        let mut used_devices = HashSet::new();
        let mut scene_ids = HashSet::new();
        let mut slot_ids = HashSet::new();
        for s in &self.scenes {
            if !scene_ids.insert(s.id) {
                return Err(ValidationError::DuplicateScene(s.id.0));
            }
        }
        for t in &self.tracks {
            if !track_ids.insert(t.id) {
                return Err(ValidationError::DuplicateTrack(t.id.0));
            }
            check_mixer(&t.mixer)?;
            for d in &t.chain {
                if !self.devices.contains_key(d) {
                    return Err(ValidationError::MissingDevice {
                        track: t.id.0,
                        device: d.0,
                    });
                }
                if !used_devices.insert(*d) {
                    return Err(ValidationError::SharedDevice(d.0));
                }
            }
            for c in &t.clips {
                if !self.clips.contains_key(&c.clip) {
                    return Err(ValidationError::MissingClip {
                        track: t.id.0,
                        clip: c.clip.0,
                    });
                }
                if c.length.0 <= 0 {
                    return Err(ValidationError::BadInstanceLength(c.id.0));
                }
            }
            if t.slots.len() != self.scenes.len() {
                return Err(ValidationError::SlotCount(t.id.0));
            }
            for s in t.slots.iter().flatten() {
                if !slot_ids.insert(s.id) {
                    return Err(ValidationError::DuplicateSlot(s.id.0));
                }
                if !self.clips.contains_key(&s.clip) {
                    return Err(ValidationError::MissingClip {
                        track: t.id.0,
                        clip: s.clip.0,
                    });
                }
                if let Some(f) = &s.launch.follow
                    && (f.after_loops == 0 || !(0.0..=1.0).contains(&f.chance))
                {
                    return Err(ValidationError::BadFollow(t.id.0));
                }
            }
            if t.clips.windows(2).any(|w| w[1].start < w[0].start) {
                return Err(ValidationError::UnsortedInstances(t.id.0));
            }
        }
        check_mixer(&self.master)?;
        for d in &self.master_chain {
            if !self.devices.contains_key(d) {
                return Err(ValidationError::MissingMasterDevice(d.0));
            }
            if !used_devices.insert(*d) {
                return Err(ValidationError::SharedDevice(d.0));
            }
        }
        for (id, dev) in &self.devices {
            if *id != dev.id {
                return Err(ValidationError::KeyMismatch);
            }
            if let Some((k, _)) = dev.params.iter().find(|(_, v)| !(0.0..=1.0).contains(*v)) {
                return Err(ValidationError::BadParam(k.clone()));
            }
        }
        for (id, clip) in &self.clips {
            if *id != clip.id {
                return Err(ValidationError::KeyMismatch);
            }
            if clip.length.0 <= 0 {
                return Err(ValidationError::BadClipLength(clip.id.0));
            }
            let ClipContent::Notes(notes) = &clip.content;
            if notes.windows(2).any(|w| w[1].sort_key() < w[0].sort_key()) {
                return Err(ValidationError::UnsortedNotes(clip.id.0));
            }
            if let Some(n) = notes
                .iter()
                .find(|n| n.pitch > 127 || n.length.0 <= 0 || !(0.0..=1.0).contains(&n.velocity))
            {
                return Err(ValidationError::BadNote {
                    clip: clip.id.0,
                    note: n.id.0,
                });
            }
        }
        if self.loop_region.end <= self.loop_region.start {
            return Err(ValidationError::BadLoop);
        }
        Ok(())
    }
}

fn check_mixer(m: &crate::MixerState) -> Result<(), ValidationError> {
    let ok =
        (crate::MIN_DB..=crate::MAX_DB).contains(&m.volume_db) && (-1.0..=1.0).contains(&m.pan);
    if ok {
        Ok(())
    } else {
        Err(ValidationError::BadMixer)
    }
}
