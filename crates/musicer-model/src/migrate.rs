//! Upgrades of documents written by earlier versions.

use crate::document::Document;
use crate::launch::{LaunchSettings, SlotClip};
use crate::template::{DEFAULT_SCENES, scenes};
use std::sync::Arc;

/// Format 1 (M0) had no sketch grid: each track played its timeline clips.
/// Moves each track's timeline clips into the grid, the first into the
/// first scene, so the project plays as before once its first scene is
/// launched.
pub fn timeline_to_scenes(mut doc: Document) -> Document {
    if !doc.scenes.is_empty() {
        return doc;
    }
    let needed = doc.tracks.iter().map(|t| t.clips.len()).max().unwrap_or(0);
    doc.scenes = scenes(needed.max(DEFAULT_SCENES));
    for i in 0..doc.tracks.len() {
        let mut t = (*doc.tracks[i]).clone();
        t.slots = vec![None; doc.scenes.len()];
        for (slot, inst) in t.slots.iter_mut().zip(t.clips.drain(..)) {
            *slot = Some(SlotClip {
                id: inst.id,
                clip: inst.clip,
                launch: LaunchSettings::default(),
            });
        }
        doc.tracks.set(i, Arc::new(t));
    }
    doc
}
