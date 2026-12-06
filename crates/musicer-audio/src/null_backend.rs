use crate::{AudioError, AudioPrefs, OpenBackend, Stream, StreamInfo};
use musicer_engine_api::{AudioCallback, EngineStatus};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Runs the engine on a timer and discards the output.
pub(crate) struct NullBackend {
    info: StreamInfo,
}

pub(crate) fn open(prefs: &AudioPrefs) -> NullBackend {
    NullBackend {
        info: StreamInfo {
            backend: crate::BackendKind::Null,
            device: "none".into(),
            sample_rate: prefs.sample_rate,
            buffer_size: prefs.period_frames,
        },
    }
}

struct Running {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl OpenBackend for NullBackend {
    fn info(&self) -> &StreamInfo {
        &self.info
    }

    fn start(
        self: Box<Self>,
        mut callback: Box<dyn AudioCallback>,
        _status: Arc<EngineStatus>,
    ) -> Result<Stream, AudioError> {
        let info = self.info;
        let period = info.buffer_size as usize;
        let period_time = Duration::from_secs_f64(period as f64 / info.sample_rate as f64);
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let handle = std::thread::Builder::new()
            .name("musicer-null-audio".into())
            .spawn(move || {
                let mut l = vec![0.0f32; period];
                let mut r = vec![0.0f32; period];
                let mut next = Instant::now();
                while !stop2.load(Ordering::Relaxed) {
                    {
                        let mut outs: [&mut [f32]; 2] = [&mut l, &mut r];
                        callback.process(&mut outs);
                    }
                    next += period_time;
                    let now = Instant::now();
                    if next > now {
                        std::thread::sleep(next - now);
                    } else {
                        next = now;
                    }
                }
            })
            .map_err(|e| AudioError::Thread(e.to_string()))?;
        Ok(Stream::new(
            info,
            Box::new(Running {
                stop,
                handle: Some(handle),
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Counter(Arc<AtomicUsize>);
    impl AudioCallback for Counter {
        fn process(&mut self, outputs: &mut [&mut [f32]]) {
            self.0.fetch_add(outputs[0].len(), Ordering::Relaxed);
        }
    }

    #[test]
    fn null_backend_runs_in_real_time() {
        let frames = Arc::new(AtomicUsize::new(0));
        let b = Box::new(open(&AudioPrefs::default()));
        let stream = b
            .start(Box::new(Counter(frames.clone())), Arc::default())
            .unwrap();
        std::thread::sleep(Duration::from_millis(200));
        drop(stream);
        let n = frames.load(Ordering::Relaxed);
        assert!(
            (7_000..=13_000).contains(&n),
            "about 9600 frames in 200 ms, got {n}"
        );
    }
}
