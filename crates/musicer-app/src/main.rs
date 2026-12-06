//! The `musicer` executable.

use anyhow::{Context, Result, bail};
use musicer_audio::{AudioPrefs, BackendChoice};
use musicer_session::{Session, SessionConfig};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

// In debug builds every allocation on the audio thread aborts the process
// (spec §8.3.1). Release builds use the system allocator unchecked.
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const USAGE: &str = "\
Usage: musicer [OPTIONS] [PROJECT]

Arguments:
  [PROJECT]              Project folder (….musicer) to open

Options:
  --backend <NAME>       Audio backend: auto (default), jack, alsa or null
  --alsa-device <NAME>   ALSA device (default: \"default\")
  --sample-rate <HZ>     Requested sample rate (default: 48000)
  --period <FRAMES>      Requested period size (default: 256); under JACK
                         this is a request to PipeWire, which may differ
  --probe-audio          Open audio for two seconds, report, and exit (silent)
  -h, --help             Show this help
  -V, --version          Show the version

Environment:
  RUST_LOG               Log filter, e.g. RUST_LOG=musicer=debug";

struct Args {
    config: SessionConfig,
    probe: bool,
}

fn parse_args() -> Result<Option<Args>> {
    let mut config = SessionConfig {
        backend: BackendChoice::Auto,
        audio: AudioPrefs::default(),
        project: None,
    };
    let mut probe = false;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().with_context(|| format!("{name} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("musicer {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--backend" => {
                config.backend = value("--backend")?.parse().map_err(anyhow::Error::msg)?;
            }
            "--alsa-device" => config.audio.alsa_device = value("--alsa-device")?,
            "--sample-rate" => {
                config.audio.sample_rate = value("--sample-rate")?
                    .parse()
                    .context("--sample-rate must be a number")?;
            }
            "--period" => {
                config.audio.period_frames = value("--period")?
                    .parse()
                    .context("--period must be a number")?;
            }
            "--probe-audio" => probe = true,
            s if s.starts_with('-') => bail!("unknown option {s}\n\n{USAGE}"),
            path => {
                if config.project.is_some() {
                    bail!("only one project can be opened");
                }
                config.project = Some(PathBuf::from(path));
            }
        }
    }
    Ok(Some(Args { config, probe }))
}

fn probe(session: &Session) {
    let info = session.stream_info();
    for note in session.startup_notes() {
        println!("skipped: {note}");
    }
    println!(
        "backend: {} ({})\nsample rate: {} Hz\nbuffer: {} frames ({:.1} ms)",
        info.backend,
        info.device,
        info.sample_rate,
        info.buffer_size,
        info.latency_ms()
    );
    std::thread::sleep(Duration::from_secs(2));
    let status = session.status();
    println!(
        "after 2 s: {} frames processed, DSP load {:.1}%, {} dropouts",
        status.frames_processed.load(Ordering::Relaxed),
        status.dsp_load() * 100.0,
        status.xruns.load(Ordering::Relaxed)
    );
}

/// Under PipeWire's JACK layer the graph runs at the largest latency any
/// client asks for, often 1024 frames. Ask for our period instead, unless
/// the user set it. Must run before any thread starts.
fn request_pipewire_latency(prefs: &AudioPrefs) {
    if std::env::var_os("PIPEWIRE_LATENCY").is_none() {
        let value = format!("{}/{}", prefs.period_frames, prefs.sample_rate);
        // SAFETY: called from main before any other thread exists.
        unsafe { std::env::set_var("PIPEWIRE_LATENCY", value) };
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,wgpu=warn,naga=warn,eframe=warn".into()),
        )
        .init();
    let Some(args) = parse_args()? else {
        return Ok(());
    };
    request_pipewire_latency(&args.config.audio);
    let session = Session::start(args.config).context("could not start the audio engine")?;
    if args.probe {
        probe(&session);
        return Ok(());
    }
    musicer_ui::run(session).map_err(|e| anyhow::anyhow!("window error: {e}"))
}
