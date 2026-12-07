use musicer_core::define_id;

define_id!(
    /// Identifies a track.
    TrackId
);
define_id!(
    /// Identifies clip content (shared by linked instances).
    ClipId
);
define_id!(
    /// Identifies one placement of a clip on a track.
    ClipInstanceId
);
define_id!(
    /// Identifies a device in a track's chain.
    DeviceId
);
define_id!(
    /// Identifies a note within a clip.
    NoteId
);
define_id!(
    /// Identifies a scene (a row of the sketch grid).
    SceneId
);
