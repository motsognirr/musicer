//! The sketch grid: scenes, slots and launch settings (spec §6.2.1, §7.3).

use crate::ids::{ClipId, ClipInstanceId, SceneId};
use musicer_time::{MusicalTime, TimeSignature};
use serde::{Deserialize, Serialize};

/// A row of the sketch grid: a set of clips launched together.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Scene {
    pub id: SceneId,
    /// May be empty: the grid then shows the scene's number.
    pub name: String,
}

impl Scene {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: SceneId::new(),
            name: name.into(),
        }
    }
}

/// A clip in a sketch-grid cell.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct SlotClip {
    /// Identifies this placement. The engine reports which one is playing.
    pub id: ClipInstanceId,
    /// The content. Loops over the clip's length while it plays.
    pub clip: ClipId,
    #[serde(default)]
    pub launch: LaunchSettings,
}

impl SlotClip {
    pub fn new(clip: ClipId) -> Self {
        Self {
            id: ClipInstanceId::new(),
            clip,
            launch: LaunchSettings::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct LaunchSettings {
    /// `None` uses the project's launch quantization.
    pub quantize: Option<LaunchQuantize>,
    pub follow: Option<FollowAction>,
}

/// Where a launch waits for: the next multiple of this length, counted
/// from when the transport started.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum LaunchQuantize {
    /// Immediately (at the next audio block).
    None,
    Sixteenth,
    Eighth,
    Quarter,
    Half,
    #[default]
    Bar,
    TwoBars,
    FourBars,
    EightBars,
}

impl LaunchQuantize {
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Sixteenth,
        Self::Eighth,
        Self::Quarter,
        Self::Half,
        Self::Bar,
        Self::TwoBars,
        Self::FourBars,
        Self::EightBars,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Sixteenth => "1/16",
            Self::Eighth => "1/8",
            Self::Quarter => "1/4",
            Self::Half => "1/2",
            Self::Bar => "1 bar",
            Self::TwoBars => "2 bars",
            Self::FourBars => "4 bars",
            Self::EightBars => "8 bars",
        }
    }

    /// The launch grid in `signature`. Zero means no quantization.
    pub fn grid(self, signature: TimeSignature) -> MusicalTime {
        let bar = signature.bar_length();
        match self {
            Self::None => MusicalTime::ZERO,
            Self::Sixteenth => MusicalTime::fraction(1, 16),
            Self::Eighth => MusicalTime::fraction(1, 8),
            Self::Quarter => MusicalTime::fraction(1, 4),
            Self::Half => MusicalTime::fraction(1, 2),
            Self::Bar => bar,
            Self::TwoBars => MusicalTime(bar.0 * 2),
            Self::FourBars => MusicalTime(bar.0 * 4),
            Self::EightBars => MusicalTime(bar.0 * 8),
        }
    }
}

/// What happens after a clip has played a number of times.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct FollowAction {
    pub action: FollowKind,
    /// How many times the clip plays before the action is considered (≥ 1).
    pub after_loops: u32,
    /// Chance (0–1) that the action happens. Otherwise the clip plays
    /// `after_loops` more times and the action is considered again.
    pub chance: f32,
}

impl Default for FollowAction {
    fn default() -> Self {
        Self {
            action: FollowKind::Next,
            after_loops: 1,
            chance: 1.0,
        }
    }
}

/// The clip a follow action launches, among the clips on the same track.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FollowKind {
    /// The next clip down, wrapping to the top.
    Next,
    /// The previous clip up, wrapping to the bottom.
    Previous,
    /// The topmost clip.
    First,
    /// Another clip, chosen at random.
    Random,
    /// Any clip, chosen at random; may be the same one again.
    Any,
    /// Stop the track.
    Stop,
}

impl FollowKind {
    pub const ALL: [Self; 6] = [
        Self::Next,
        Self::Previous,
        Self::First,
        Self::Random,
        Self::Any,
        Self::Stop,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::First => "First",
            Self::Random => "Random other",
            Self::Any => "Any",
            Self::Stop => "Stop",
        }
    }
}
