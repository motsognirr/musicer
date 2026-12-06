//! Audio backends (spec §8.13, §9.5).
//!
//! * **JACK** is primary. It works with PipeWire's JACK implementation, the
//!   default on current distributions, and with JACK2.
//! * **ALSA** direct is the fallback for systems without a JACK server.
//! * **Null** runs the engine on a timer with no device (headless use).
//!
//! The engine processes any buffer size the backend delivers, so backends
//! never need to reconfigure it.

mod alsa_backend;
mod jack_backend;
mod null_backend;
mod rt;

use musicer_engine_api::{AudioCallback, EngineStatus};
use std::sync::Arc;

pub use rt::set_realtime_priority;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BackendKind {
    Jack,
    Alsa,
    Null,
}

impl std::fmt::Display for BackendKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            BackendKind::Jack => "JACK",
            BackendKind::Alsa => "ALSA",
            BackendKind::Null => "no audio device",
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BackendChoice {
    /// JACK, then ALSA, then null.
    Auto,
    Only(BackendKind),
}

impl std::str::FromStr for BackendChoice {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "auto" => Ok(BackendChoice::Auto),
            "jack" | "pipewire" => Ok(BackendChoice::Only(BackendKind::Jack)),
            "alsa" => Ok(BackendChoice::Only(BackendKind::Alsa)),
            "null" | "none" => Ok(BackendChoice::Only(BackendKind::Null)),
            other => Err(format!(
                "unknown audio backend \"{other}\" (use auto, jack, alsa or null)"
            )),
        }
    }
}

/// Requested settings. JACK ignores them: the server decides.
#[derive(Clone, Debug)]
pub struct AudioPrefs {
    pub sample_rate: u32,
    pub period_frames: u32,
    pub alsa_device: String,
}

impl Default for AudioPrefs {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            period_frames: 256,
            alsa_device: "default".into(),
        }
    }
}

/// What was actually opened.
#[derive(Clone, Debug)]
pub struct StreamInfo {
    pub backend: BackendKind,
    pub device: String,
    pub sample_rate: u32,
    /// Nominal frames per callback.
    pub buffer_size: u32,
}

impl StreamInfo {
    pub fn latency_ms(&self) -> f64 {
        self.buffer_size as f64 * 1000.0 / self.sample_rate as f64
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("JACK: {0}")]
    Jack(String),
    #[error("ALSA: {0}")]
    Alsa(String),
    #[error("could not start the audio thread: {0}")]
    Thread(String),
}

/// An opened but not yet running device. Opening first tells the engine
/// the sample rate before it is created.
pub trait OpenBackend: Send {
    fn info(&self) -> &StreamInfo;
    /// Starts calling `callback` on the real-time thread. Underruns the
    /// backend detects are counted in `status.xruns`.
    fn start(
        self: Box<Self>,
        callback: Box<dyn AudioCallback>,
        status: Arc<EngineStatus>,
    ) -> Result<Stream, AudioError>;
}

/// A running stream. Dropping it stops audio.
pub struct Stream {
    info: StreamInfo,
    _inner: Box<dyn Send>,
}

impl Stream {
    pub(crate) fn new(info: StreamInfo, inner: Box<dyn Send>) -> Self {
        Self {
            info,
            _inner: inner,
        }
    }

    pub fn info(&self) -> &StreamInfo {
        &self.info
    }
}

/// Opens a backend. With [`BackendChoice::Auto`], falls through JACK →
/// ALSA → null and reports why each earlier one failed.
pub fn open(
    choice: BackendChoice,
    prefs: &AudioPrefs,
) -> Result<(Box<dyn OpenBackend>, Vec<String>), AudioError> {
    let mut notes = Vec::new();
    let order: &[BackendKind] = match choice {
        BackendChoice::Auto => &[BackendKind::Jack, BackendKind::Alsa, BackendKind::Null],
        BackendChoice::Only(BackendKind::Jack) => &[BackendKind::Jack],
        BackendChoice::Only(BackendKind::Alsa) => &[BackendKind::Alsa],
        BackendChoice::Only(BackendKind::Null) => &[BackendKind::Null],
    };
    let mut last_err = None;
    for kind in order {
        let result: Result<Box<dyn OpenBackend>, AudioError> = match kind {
            BackendKind::Jack => jack_backend::open().map(|b| Box::new(b) as _),
            BackendKind::Alsa => alsa_backend::open(prefs).map(|b| Box::new(b) as _),
            BackendKind::Null => Ok(Box::new(null_backend::open(prefs))),
        };
        match result {
            Ok(b) => return Ok((b, notes)),
            Err(e) => {
                notes.push(e.to_string());
                last_err = Some(e);
            }
        }
    }
    Err(last_err.expect("at least one backend was tried"))
}
