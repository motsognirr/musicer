//! Default project and track templates (spec §6.5.6).

use crate::document::*;
use crate::ids::{ClipId, ClipInstanceId, DeviceId, NoteId, TrackId};
use musicer_time::{MusicalTime, TempoMap, TimeSignature, TimeSignatureMap};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The built-in instrument new tracks get.
pub const DEFAULT_INSTRUMENT: &str = "musicer.analog";

/// Track colors, cycled for new tracks.
pub const TRACK_COLORS: [[u8; 3]; 8] = [
    [0xE0, 0x6C, 0x5A],
    [0xE8, 0xA8, 0x4A],
    [0xC9, 0xC9, 0x4E],
    [0x6C, 0xBF, 0x6A],
    [0x4F, 0xB3, 0xBF],
    [0x5B, 0x8D, 0xE0],
    [0x9B, 0x7B, 0xE0],
    [0xD0, 0x6C, 0xB8],
];

/// An instrument track with one device and one looped, empty clip.
pub fn instrument_track(
    name: &str,
    color: [u8; 3],
    instrument_type: &str,
    clip_length: MusicalTime,
) -> (Track, Device, Clip) {
    let device = Device {
        id: DeviceId::new(),
        kind: DeviceKind::Builtin {
            type_id: instrument_type.to_owned(),
            version: 1,
        },
        name: name.to_owned(),
        params: BTreeMap::new(),
        enabled: true,
    };
    let clip = Clip {
        id: ClipId::new(),
        name: name.to_owned(),
        length: clip_length,
        content: ClipContent::Notes(Vec::new()),
    };
    let track = Track {
        id: TrackId::new(),
        kind: TrackKind::Instrument,
        name: name.to_owned(),
        color,
        chain: vec![device.id],
        mixer: MixerState {
            volume_db: -6.0,
            ..MixerState::default()
        },
        clips: vec![ClipInstance {
            id: ClipInstanceId::new(),
            clip: clip.id,
            start: MusicalTime::ZERO,
            length: clip_length,
            offset: MusicalTime::ZERO,
            looped: true,
        }],
    };
    (track, device, clip)
}

/// A new project: 120 BPM, 4/4, a 4-bar loop and one instrument track with
/// a short pattern so pressing play makes sound immediately.
pub fn default_project() -> Document {
    let bars = MusicalTime::beats(16);
    let (track, device, mut clip) =
        instrument_track("Analog", TRACK_COLORS[5], DEFAULT_INSTRUMENT, bars);
    let ClipContent::Notes(notes) = &mut clip.content;
    // A-minor arpeggio, one note per eighth for the first bar.
    let eighth = MusicalTime::fraction(1, 8);
    for (i, pitch) in [57u8, 60, 64, 69, 64, 60, 57, 52].into_iter().enumerate() {
        notes.push(Note {
            id: NoteId::new(),
            start: MusicalTime(eighth.0 * i as i64),
            length: eighth,
            pitch,
            velocity: 0.8,
            muted: false,
        });
    }
    notes.sort_by_key(|n| n.sort_key());

    let mut doc = Document {
        meta: Arc::new(ProjectMeta {
            title: "Untitled".into(),
        }),
        time: Arc::new(TimeMaps {
            tempo: TempoMap::constant(120.0).expect("valid tempo"),
            signature: TimeSignatureMap::constant(TimeSignature::FOUR_FOUR),
        }),
        loop_region: LoopRegion {
            enabled: true,
            start: MusicalTime::ZERO,
            end: bars,
        },
        tracks: imbl::Vector::new(),
        clips: imbl::OrdMap::new(),
        devices: imbl::OrdMap::new(),
        master: MixerState::default(),
        master_chain: Vec::new(),
    };
    doc.devices.insert(device.id, Arc::new(device));
    doc.clips.insert(clip.id, Arc::new(clip));
    doc.tracks.push_back(Arc::new(track));
    doc
}
