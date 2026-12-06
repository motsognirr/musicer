//! A running Musicer session (spec §8.1, §8.3).
//!
//! ```text
//! UI ──SessionCmd──▶ model thread ──EngineMsg──▶ audio thread
//!  ▲                   │ (history, compiler,        ▲
//!  └── snapshots ◀─────┘  project I/O)              │
//!  └────────────── live notes ──────────────────────┘
//! ```
//!
//! The UI never waits for the model thread: it reads the latest published
//! document, history labels and meters from lock-free snapshots.

use arc_swap::ArcSwap;
use crossbeam_channel::{Receiver, Sender};
use musicer_audio::{AudioPrefs, BackendChoice, Stream, StreamInfo};
use musicer_compiler::{Compiler, MeterMap, instrument_key};
use musicer_core::gc::GcThread;
use musicer_engine::{EngineConfig, EngineHandle, EngineMsg, MAX_ARMED};
use musicer_engine_api::{EngineStatus, LiveEvent, LiveSender};
use musicer_model::{Command, Document, GestureId, History, LaunchQuantize, SceneId, TrackId};
use musicer_time::MusicalTime;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub use musicer_audio;
pub use musicer_compiler::MeterMap as Meters;

/// Requests from the UI to the model thread.
#[derive(Debug)]
pub enum SessionCmd {
    Edit {
        command: Command,
        gesture: Option<GestureId>,
        label: Option<String>,
    },
    Undo,
    Redo,
    Play,
    Stop,
    TogglePlay,
    Locate(MusicalTime),
    SetMetronome(bool),
    /// Launches the clip in a grid cell at its launch quantization; an
    /// empty cell stops the track. Starts the transport if it is stopped.
    LaunchSlot {
        track: TrackId,
        scene: SceneId,
    },
    /// Launches a scene's row: each track plays its cell, and tracks with
    /// an empty cell stop. Starts the transport if it is stopped.
    LaunchScene(SceneId),
    /// Stops a track's grid clip at the next launch point.
    StopTrack(TrackId),
    /// Stops every grid clip at the next launch point.
    StopAllClips,
    /// Tracks that receive live notes.
    SetArmed(Vec<TrackId>),
    /// Saves to the given folder, or to the current one.
    Save(Option<PathBuf>),
    Open(PathBuf),
    New,
    Shutdown,
}

#[derive(Clone, Debug, Default)]
pub struct HistoryInfo {
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub steps: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ProjectInfo {
    pub path: Option<PathBuf>,
    /// Changed since the last save or open.
    pub dirty: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeLevel {
    Info,
    Error,
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub level: NoticeLevel,
    pub text: String,
}

type Repaint = Arc<dyn Fn() + Send + Sync>;

/// State the model thread publishes for the UI.
pub struct Shared {
    pub doc: ArcSwap<Document>,
    pub history: ArcSwap<HistoryInfo>,
    pub meters: ArcSwap<MeterMap>,
    pub project: ArcSwap<ProjectInfo>,
    pub metronome: std::sync::atomic::AtomicBool,
    notices: Mutex<Vec<Notice>>,
    repaint: Mutex<Option<Repaint>>,
}

impl Shared {
    fn notify(&self, level: NoticeLevel, text: impl Into<String>) {
        let text = text.into();
        match level {
            NoticeLevel::Info => tracing::info!("{text}"),
            NoticeLevel::Error => tracing::error!("{text}"),
        }
        self.notices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Notice { level, text });
        self.repaint();
    }

    fn repaint(&self) {
        let r = self
            .repaint
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(r) = r {
            r();
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Audio(#[from] musicer_audio::AudioError),
    #[error(transparent)]
    Project(#[from] musicer_project::ProjectError),
    #[error("could not start the model thread: {0}")]
    Thread(std::io::Error),
}

pub struct SessionConfig {
    pub backend: BackendChoice,
    pub audio: AudioPrefs,
    /// Project folder to open instead of the default project.
    pub project: Option<PathBuf>,
}

/// Handle to a running session, owned by the UI.
///
/// Field order matters for shutdown: the model thread stops first, then
/// audio, then the garbage collector drains what audio released.
pub struct Session {
    cmd_tx: Sender<SessionCmd>,
    model_thread: Option<JoinHandle<()>>,
    stream: Option<Stream>,
    gc: Option<GcThread>,
    shared: Arc<Shared>,
    status: Arc<EngineStatus>,
    live: LiveSender,
    stream_info: StreamInfo,
    startup_notes: Vec<String>,
}

impl Session {
    pub fn start(config: SessionConfig) -> Result<Self, SessionError> {
        let doc = match &config.project {
            Some(path) => musicer_project::load(path)?,
            None => musicer_model::template::default_project(),
        };
        let (backend, startup_notes) = musicer_audio::open(config.backend, &config.audio)?;
        let info = backend.info().clone();
        let engine = musicer_engine::create(EngineConfig::new(info.sample_rate as f64));
        let status = engine.handle.status().clone();
        status
            .buffer_size
            .store(info.buffer_size, std::sync::atomic::Ordering::Relaxed);
        let stream = backend.start(Box::new(engine.audio), status.clone())?;
        let gc = engine.gc.spawn(Duration::from_millis(20));

        let shared = Arc::new(Shared {
            doc: ArcSwap::from_pointee(doc.clone()),
            history: ArcSwap::from_pointee(HistoryInfo::default()),
            meters: ArcSwap::from_pointee(MeterMap::default()),
            project: ArcSwap::from_pointee(ProjectInfo {
                path: config.project.clone(),
                dirty: false,
            }),
            metronome: Default::default(),
            notices: Mutex::new(Vec::new()),
            repaint: Mutex::new(None),
        });
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
        let mut model = ModelThread::new(doc, config.project, engine.handle, shared.clone());
        model.publish_all();
        let model_thread = std::thread::Builder::new()
            .name("musicer-model".into())
            .spawn(move || model.run(cmd_rx))
            .map_err(SessionError::Thread)?;

        Ok(Self {
            cmd_tx,
            model_thread: Some(model_thread),
            stream: Some(stream),
            gc: Some(gc),
            shared,
            status,
            live: engine.live,
            stream_info: info,
            startup_notes,
        })
    }

    pub fn send(&self, cmd: SessionCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn edit(&self, command: Command) {
        self.send(SessionCmd::Edit {
            command,
            gesture: None,
            label: None,
        });
    }

    pub fn edit_gesture(
        &self,
        command: Command,
        gesture: Option<GestureId>,
        label: Option<String>,
    ) {
        self.send(SessionCmd::Edit {
            command,
            gesture,
            label,
        });
    }

    /// Sends a live note event straight to the audio thread.
    pub fn live(&mut self, event: LiveEvent) {
        if !self.live.send(event) {
            self.status
                .dropped_events
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn doc(&self) -> Arc<Document> {
        self.shared.doc.load_full()
    }

    pub fn history(&self) -> Arc<HistoryInfo> {
        self.shared.history.load_full()
    }

    pub fn meters(&self) -> Arc<MeterMap> {
        self.shared.meters.load_full()
    }

    pub fn project(&self) -> Arc<ProjectInfo> {
        self.shared.project.load_full()
    }

    pub fn metronome(&self) -> bool {
        self.shared
            .metronome
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn status(&self) -> &EngineStatus {
        &self.status
    }

    pub fn stream_info(&self) -> &StreamInfo {
        &self.stream_info
    }

    /// Why earlier backends were skipped when opening audio.
    pub fn startup_notes(&self) -> &[String] {
        &self.startup_notes
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(
            &mut *self
                .shared
                .notices
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    /// Called by the model thread whenever new state is published.
    pub fn set_repaint(&self, f: impl Fn() + Send + Sync + 'static) {
        *self
            .shared
            .repaint
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(f));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(SessionCmd::Shutdown);
        if let Some(t) = self.model_thread.take() {
            let _ = t.join();
        }
        drop(self.stream.take());
        drop(self.gc.take());
    }
}

/// Default folder for a project that has never been saved.
pub fn default_project_path(title: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = home.join("Music").join("Musicer");
    let safe: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = if safe.trim().is_empty() {
        "Untitled".to_owned()
    } else {
        safe
    };
    let mut path = musicer_project::with_extension(&dir.join(&safe));
    let mut n = 2;
    while path.exists() {
        path = musicer_project::with_extension(&dir.join(format!("{safe} {n}")));
        n += 1;
    }
    path
}

struct ModelThread {
    history: History,
    compiler: Compiler,
    engine: EngineHandle,
    shared: Arc<Shared>,
    path: Option<PathBuf>,
    saved: Arc<Document>,
    armed: Vec<TrackId>,
    armed_keys: [Option<musicer_engine_api::NodeKey>; MAX_ARMED],
    metronome: bool,
    /// Launches wait until the engine has the grid they refer to.
    after_sync: Vec<EngineMsg>,
}

impl ModelThread {
    fn new(
        doc: Document,
        path: Option<PathBuf>,
        engine: EngineHandle,
        shared: Arc<Shared>,
    ) -> Self {
        let history = History::new(doc);
        let saved = history.current().clone();
        let mut m = Self {
            compiler: Compiler::new(engine.sample_rate()),
            history,
            engine,
            shared,
            path,
            saved,
            armed: Vec::new(),
            armed_keys: [None; MAX_ARMED],
            metronome: false,
            after_sync: Vec::new(),
        };
        m.cue_first_scene();
        m.sync_engine();
        m
    }

    fn run(mut self, rx: Receiver<SessionCmd>) {
        while let Ok(cmd) = rx.recv() {
            if matches!(cmd, SessionCmd::Shutdown) {
                self.engine.send(EngineMsg::Stop);
                break;
            }
            self.handle(cmd);
            // Apply every queued command before publishing, so a fast knob
            // drag compiles once per batch instead of once per event.
            while let Ok(cmd) = rx.try_recv() {
                if matches!(cmd, SessionCmd::Shutdown) {
                    self.engine.send(EngineMsg::Stop);
                    return;
                }
                self.handle(cmd);
            }
            self.sync_engine();
            self.publish_all();
        }
    }

    fn handle(&mut self, cmd: SessionCmd) {
        match cmd {
            SessionCmd::Edit {
                command,
                gesture,
                label,
            } => {
                if let Err(e) = self.history.apply(&command, gesture, label) {
                    self.shared
                        .notify(NoticeLevel::Error, format!("{}: {e}", command.label()));
                }
            }
            SessionCmd::Undo => {
                self.history.undo();
            }
            SessionCmd::Redo => {
                self.history.redo();
            }
            // Transport messages queue behind launches, so a launch and a
            // play in one batch reach the engine in the order they were made.
            SessionCmd::Play => self.after_sync.push(EngineMsg::Play),
            SessionCmd::Stop => self.after_sync.push(EngineMsg::Stop),
            SessionCmd::TogglePlay => {
                self.after_sync.push(if self.will_play() {
                    EngineMsg::Stop
                } else {
                    EngineMsg::Play
                });
            }
            SessionCmd::Locate(t) => self.after_sync.push(EngineMsg::Locate(t)),
            SessionCmd::SetMetronome(on) => {
                self.metronome = on;
                self.shared
                    .metronome
                    .store(on, std::sync::atomic::Ordering::Relaxed);
                self.engine.send(EngineMsg::SetMetronome(on));
            }
            SessionCmd::LaunchSlot { track, scene } => {
                let doc = self.history.current().clone();
                if doc.track(track).is_some() && doc.scene_index(scene).is_some() {
                    let slot = doc.slot(track, scene);
                    let q = slot
                        .and_then(|s| s.launch.quantize)
                        .unwrap_or(doc.launch_quantize);
                    self.launch(&doc, track, slot.map(|s| s.id.0), q);
                    self.start_transport();
                }
            }
            SessionCmd::LaunchScene(scene) => {
                let doc = self.history.current().clone();
                if doc.scene_index(scene).is_some() {
                    // Each clip keeps its own quantization, as when it is
                    // launched alone.
                    for t in &doc.tracks {
                        let slot = doc.slot(t.id, scene);
                        let q = slot
                            .and_then(|s| s.launch.quantize)
                            .unwrap_or(doc.launch_quantize);
                        self.launch(&doc, t.id, slot.map(|s| s.id.0), q);
                    }
                    self.start_transport();
                }
            }
            SessionCmd::StopTrack(track) => {
                let doc = self.history.current().clone();
                self.launch(&doc, track, None, doc.launch_quantize);
            }
            SessionCmd::StopAllClips => {
                let doc = self.history.current().clone();
                for t in &doc.tracks {
                    self.launch(&doc, t.id, None, doc.launch_quantize);
                }
            }
            SessionCmd::SetArmed(tracks) => self.armed = tracks,
            SessionCmd::Save(path) => self.save(path),
            SessionCmd::Open(path) => match musicer_project::load(&path) {
                Ok(doc) => {
                    self.replace_document(doc, Some(path.clone()));
                    self.shared
                        .notify(NoticeLevel::Info, format!("Opened {}", path.display()));
                }
                Err(e) => self
                    .shared
                    .notify(NoticeLevel::Error, format!("Could not open project: {e}")),
            },
            SessionCmd::New => {
                self.replace_document(musicer_model::template::default_project(), None)
            }
            SessionCmd::Shutdown => {}
        }
    }

    fn replace_document(&mut self, doc: Document, path: Option<PathBuf>) {
        self.after_sync.clear();
        self.engine.send(EngineMsg::Stop);
        self.engine.send(EngineMsg::Locate(MusicalTime::ZERO));
        self.history = History::new(doc);
        self.saved = self.history.current().clone();
        self.path = path;
        self.cue_first_scene();
    }

    /// Queues a launch (or a stop, with `slot: None`) for after the next sync.
    fn launch(&mut self, doc: &Document, track: TrackId, slot: Option<u64>, q: LaunchQuantize) {
        let signature = doc.time.signature.signature_at(MusicalTime::ZERO);
        self.after_sync.push(EngineMsg::Launch {
            track: track.0,
            slot,
            quantize: q.grid(signature),
        });
    }

    fn start_transport(&mut self) {
        if !self.will_play() {
            self.after_sync.push(EngineMsg::Play);
        }
    }

    /// Whether the transport plays once the queued messages are sent: the
    /// last queued Play or Stop decides, else the engine's current state.
    fn will_play(&self) -> bool {
        self.after_sync
            .iter()
            .rev()
            .find_map(|m| match m {
                EngineMsg::Play => Some(true),
                EngineMsg::Stop => Some(false),
                _ => None,
            })
            .unwrap_or_else(|| {
                self.engine
                    .status()
                    .playing
                    .load(std::sync::atomic::Ordering::Relaxed)
            })
    }

    /// A project opens with its first scene cued, so play starts it.
    fn cue_first_scene(&mut self) {
        let doc = self.history.current().clone();
        let Some(scene) = doc.scenes.front().map(|s| s.id) else {
            return;
        };
        for t in &doc.tracks {
            let slot = doc.slot(t.id, scene).map(|s| s.id.0);
            self.launch(&doc, t.id, slot, LaunchQuantize::None);
        }
    }

    fn save(&mut self, path: Option<PathBuf>) {
        let doc = self.history.current().clone();
        let target = path
            .or_else(|| self.path.clone())
            .unwrap_or_else(|| default_project_path(&doc.meta.title));
        let target = musicer_project::with_extension(&target);
        match save_to(&doc, &target) {
            Ok(()) => {
                self.saved = doc;
                self.path = Some(target.clone());
                self.shared
                    .notify(NoticeLevel::Info, format!("Saved {}", target.display()));
            }
            Err(e) => self
                .shared
                .notify(NoticeLevel::Error, format!("Could not save: {e}")),
        }
    }

    /// Sends the engine whatever changed in the document and the arming.
    fn sync_engine(&mut self) {
        let doc = self.history.current().clone();
        let compiled = self.compiler.compile(&doc);
        for m in compiled.messages {
            if !self.engine.send(m) {
                tracing::error!("audio engine is not responding; a change was dropped");
            }
        }
        if let Some(meters) = compiled.meters {
            self.shared.meters.store(Arc::new(meters));
        }
        for m in self.after_sync.drain(..) {
            if !self.engine.send(m) {
                tracing::error!("audio engine is not responding; a launch was dropped");
            }
        }
        let mut keys = [None; MAX_ARMED];
        let resolved = self
            .armed
            .iter()
            .filter_map(|t| doc.track(*t))
            .filter_map(|t| instrument_key(&doc, t));
        for (slot, key) in keys.iter_mut().zip(resolved) {
            *slot = Some(key);
        }
        if keys != self.armed_keys {
            self.armed_keys = keys;
            self.engine.send(EngineMsg::SetArmed(keys));
        }
    }

    fn publish_all(&mut self) {
        let doc = self.history.current().clone();
        self.shared.history.store(Arc::new(HistoryInfo {
            undo: self.history.undo_label().map(str::to_owned),
            redo: self.history.redo_label().map(str::to_owned),
            steps: self.history.len(),
        }));
        self.shared.project.store(Arc::new(ProjectInfo {
            path: self.path.clone(),
            dirty: !Arc::ptr_eq(&doc, &self.saved) && *doc != *self.saved,
        }));
        self.shared.doc.store(doc);
        self.shared.repaint();
    }
}

fn save_to(doc: &Document, path: &Path) -> Result<(), musicer_project::ProjectError> {
    musicer_project::save(doc, path)
}
