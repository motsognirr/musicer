//! Musicer's document model (spec §8.4–§8.5).
//!
//! The [`Document`] is an immutable value with structural sharing: every
//! edit produces a new document that shares unchanged parts with the old
//! one, so undo states and variations are cheap `Arc<Document>`s. All
//! changes go through [`Command`]s, and [`History`] keeps the undo tree.
//!
//! This crate has no audio and no UI dependencies.

mod command;
mod document;
mod history;
mod ids;
mod launch;
pub mod migrate;
pub mod template;
mod validate;

pub use command::{Command, CommandError};
pub use document::{
    ChainRef, Clip, ClipContent, ClipInstance, Device, DeviceKind, Document, LoopRegion, MAX_DB,
    MIN_DB, MixerState, Note, ProjectMeta, TimeMaps, Track, TrackKind,
};
pub use history::{GestureId, History, HistoryEntry};
pub use ids::{ClipId, ClipInstanceId, DeviceId, NoteId, SceneId, TrackId};
pub use launch::{FollowAction, FollowKind, LaunchQuantize, LaunchSettings, Scene, SlotClip};
pub use validate::ValidationError;
