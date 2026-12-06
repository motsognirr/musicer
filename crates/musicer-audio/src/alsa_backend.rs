use crate::{AudioError, AudioPrefs, OpenBackend, Stream, StreamInfo};
use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use musicer_engine_api::{AudioCallback, EngineStatus};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SampleFormat {
    F32,
    I16,
}

pub(crate) struct AlsaBackend {
    pcm: PCM,
    format: SampleFormat,
    period: usize,
    info: StreamInfo,
}

fn err(e: alsa::Error) -> AudioError {
    AudioError::Alsa(e.to_string())
}

pub(crate) fn open(prefs: &AudioPrefs) -> Result<AlsaBackend, AudioError> {
    let pcm = PCM::new(&prefs.alsa_device, Direction::Playback, false).map_err(|e| {
        AudioError::Alsa(format!("cannot open device \"{}\": {e}", prefs.alsa_device))
    })?;
    let (format, rate, period) = {
        let hw = HwParams::any(&pcm).map_err(err)?;
        hw.set_channels(2).map_err(err)?;
        hw.set_access(Access::RWInterleaved).map_err(err)?;
        let format = if hw.set_format(Format::float()).is_ok() {
            SampleFormat::F32
        } else {
            hw.set_format(Format::s16()).map_err(err)?;
            SampleFormat::I16
        };
        let rate = hw
            .set_rate_near(prefs.sample_rate, ValueOr::Nearest)
            .map_err(err)?;
        let period = hw
            .set_period_size_near(prefs.period_frames as _, ValueOr::Nearest)
            .map_err(err)?;
        hw.set_buffer_size_near(period * 3).map_err(err)?;
        pcm.hw_params(&hw).map_err(err)?;
        (format, rate, period as usize)
    };
    {
        let sw = pcm.sw_params_current().map_err(err)?;
        sw.set_start_threshold(period as _).map_err(err)?;
        pcm.sw_params(&sw).map_err(err)?;
    }
    let info = StreamInfo {
        backend: crate::BackendKind::Alsa,
        device: prefs.alsa_device.clone(),
        sample_rate: rate,
        buffer_size: period as u32,
    };
    Ok(AlsaBackend {
        pcm,
        format,
        period,
        info,
    })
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

fn run(
    pcm: PCM,
    format: SampleFormat,
    period: usize,
    mut callback: Box<dyn AudioCallback>,
    stop: Arc<AtomicBool>,
    status: Arc<EngineStatus>,
) {
    if let Err(e) = crate::set_realtime_priority(70) {
        tracing::warn!("ALSA thread runs without real-time priority: {e}");
    }
    let mut l = vec![0.0f32; period];
    let mut r = vec![0.0f32; period];
    let mut f32_buf = vec![0.0f32; period * 2];
    let mut i16_buf = vec![0i16; period * 2];
    while !stop.load(Ordering::Relaxed) {
        {
            let mut outs: [&mut [f32]; 2] = [&mut l, &mut r];
            callback.process(&mut outs);
        }
        let result = match format {
            SampleFormat::F32 => {
                for i in 0..period {
                    f32_buf[2 * i] = l[i];
                    f32_buf[2 * i + 1] = r[i];
                }
                pcm.io_f32().and_then(|io| io.writei(&f32_buf))
            }
            SampleFormat::I16 => {
                for i in 0..period {
                    i16_buf[2 * i] = (l[i].clamp(-1.0, 1.0) * 32767.0) as i16;
                    i16_buf[2 * i + 1] = (r[i].clamp(-1.0, 1.0) * 32767.0) as i16;
                }
                pcm.io_i16().and_then(|io| io.writei(&i16_buf))
            }
        };
        if let Err(e) = result {
            status.xruns.fetch_add(1, Ordering::Relaxed);
            if let Err(e) = pcm.try_recover(e, true) {
                tracing::error!("ALSA stream failed and could not recover: {e}");
                break;
            }
        }
    }
    let _ = pcm.drop();
}

impl OpenBackend for AlsaBackend {
    fn info(&self) -> &StreamInfo {
        &self.info
    }

    fn start(
        self: Box<Self>,
        callback: Box<dyn AudioCallback>,
        status: Arc<EngineStatus>,
    ) -> Result<Stream, AudioError> {
        let AlsaBackend {
            pcm,
            format,
            period,
            info,
        } = *self;
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let handle = std::thread::Builder::new()
            .name("musicer-alsa".into())
            .spawn(move || run(pcm, format, period, callback, stop2, status))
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
