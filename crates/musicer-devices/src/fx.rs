//! What the built-in effects share (spec §7.10): smoothed parameters and a
//! driver that splits each block at parameter events and into short
//! control chunks.

use musicer_engine_api::{EventKind, ParamDesc, ProcessContext, ProcessStatus};

/// Samples per control chunk: coefficients follow smoothed parameters at
/// this rate.
pub(crate) const CHUNK: usize = 16;

/// Output below this (about -120 dB) counts as silence.
pub(crate) const QUIET: f32 = 1e-6;

/// Time constant of parameter smoothing.
const SMOOTHING_SECONDS: f32 = 0.01;

/// Normalized parameter values: where the user set them (`target`) and
/// where processing is (`current`). Continuous parameters glide; discrete
/// ones jump.
pub(crate) struct Params<const N: usize> {
    desc: &'static [ParamDesc],
    target: [f32; N],
    current: [f32; N],
    gliding: bool,
    sample_rate: f32,
}

impl<const N: usize> Params<N> {
    pub(crate) fn new(desc: &'static [ParamDesc]) -> Self {
        assert_eq!(desc.len(), N);
        let mut target = [0.0; N];
        for (t, d) in target.iter_mut().zip(desc) {
            *t = d.normalized_default();
        }
        Self {
            desc,
            target,
            current: target,
            gliding: false,
            sample_rate: 48_000.0,
        }
    }

    /// Jumps to the targets (the start of processing).
    pub(crate) fn activate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.current = self.target;
        self.gliding = false;
    }

    /// Sets a value at once (before processing starts).
    pub(crate) fn set_now(&mut self, index: u32, value: f32) {
        if let Some(t) = self.target.get_mut(index as usize) {
            *t = value.clamp(0.0, 1.0);
            self.current[index as usize] = *t;
        }
    }

    /// Sets a value during processing: discrete ones jump, the rest glide.
    pub(crate) fn set(&mut self, index: u32, value: f32) {
        let i = index as usize;
        if i >= N {
            return;
        }
        self.target[i] = value.clamp(0.0, 1.0);
        if self.desc[i].mapping.is_discrete() {
            self.current[i] = self.target[i];
        } else {
            self.gliding = true;
        }
    }

    /// Moves toward the targets by `n` samples. Returns true while moving.
    pub(crate) fn glide(&mut self, n: usize) -> bool {
        if !self.gliding {
            return false;
        }
        let k = 1.0 - (-(n as f32) / (SMOOTHING_SECONDS * self.sample_rate)).exp();
        let mut still = false;
        for (c, t) in self.current.iter_mut().zip(&self.target) {
            let diff = t - *c;
            if diff.abs() < 1e-5 {
                *c = *t;
            } else {
                *c += diff * k;
                still = true;
            }
        }
        self.gliding = still;
        true
    }

    pub(crate) fn is_gliding(&self) -> bool {
        self.gliding
    }

    /// The current plain value (Hz, dB, seconds, an option index, ...).
    #[inline]
    pub(crate) fn get(&self, index: usize) -> f32 {
        self.desc[index].mapping.to_plain(self.current[index])
    }

    /// The current value of an on/off or option parameter.
    #[inline]
    pub(crate) fn choice(&self, index: usize) -> usize {
        self.get(index) as usize
    }

    #[inline]
    pub(crate) fn on(&self, index: usize) -> bool {
        self.choice(index) != 0
    }

    /// The normalized values, as the device panel stores them.
    #[cfg(test)]
    pub(crate) fn normalized(&self) -> &[f32; N] {
        &self.current
    }
}

/// An effect, driven by [`process`].
pub(crate) trait Effect {
    /// A parameter event during processing.
    fn param(&mut self, index: u32, value: f32);

    /// Processes at most [`CHUNK`] frames: smooth the parameters by the
    /// chunk's length, then fill `out` from `inp`.
    fn chunk(&mut self, inp: [&[f32]; 2], out: [&mut [f32]; 2]);

    /// True when the effect has nothing left to play out (no echoes or
    /// reverb tail), so silent input gives silent output.
    fn tail_done(&self) -> bool {
        true
    }

    /// True while parameters are still moving.
    fn busy(&self) -> bool;
}

/// Runs `fx` over one block, splitting it at parameter events. Sleeps once
/// the input is silent, the output has faded out and nothing is moving.
pub(crate) fn process<E: Effect>(fx: &mut E, ctx: &mut ProcessContext<'_>) -> ProcessStatus {
    let frames = ctx.frames;
    let in_l = &ctx.input.channel(0)[..frames];
    let in_r = &ctx.input.channel(1)[..frames];
    let (out_l, out_r) = ctx.output.stereo_mut();
    let mut run = |fx: &mut E, from: usize, to: usize| {
        let mut s = from;
        while s < to {
            let e = (s + CHUNK).min(to);
            fx.chunk(
                [&in_l[s..e], &in_r[s..e]],
                [&mut out_l[s..e], &mut out_r[s..e]],
            );
            s = e;
        }
    };
    let mut pos = 0;
    for ev in ctx.events {
        let at = (ev.offset as usize).min(frames);
        if at > pos {
            run(fx, pos, at);
            pos = at;
        }
        if let EventKind::Param { index, value } = ev.kind {
            fx.param(index, value);
        }
    }
    if pos < frames {
        run(fx, pos, frames);
    }
    let input_silent = ctx.input.is_silent(frames);
    let output_quiet = ctx.output.peak(0, frames) < QUIET && ctx.output.peak(1, frames) < QUIET;
    if input_silent && output_quiet && fx.tail_done() && !fx.busy() {
        ProcessStatus::Sleep
    } else {
        ProcessStatus::Continue
    }
}

/// Moves `from` toward `to` linearly across a chunk: the value for sample
/// `i` of `n`.
#[inline]
pub(crate) fn ramp(from: f32, to: f32, i: usize, n: usize) -> f32 {
    from + (to - from) * ((i + 1) as f32 / n as f32)
}

/// Note values for tempo-synced times, with their length in beats.
pub(crate) const NOTE_VALUES: &[&str] = &[
    "1/64", "1/32T", "1/32", "1/16T", "1/32D", "1/16", "1/8T", "1/16D", "1/8", "1/4T", "1/8D",
    "1/4", "1/2T", "1/4D", "1/2", "1/2D", "1 bar", "2 bars",
];
pub(crate) const NOTE_BEATS: &[f32] = &[
    1.0 / 16.0,
    1.0 / 12.0,
    1.0 / 8.0,
    1.0 / 6.0,
    3.0 / 16.0,
    1.0 / 4.0,
    1.0 / 3.0,
    3.0 / 8.0,
    1.0 / 2.0,
    2.0 / 3.0,
    3.0 / 4.0,
    1.0,
    4.0 / 3.0,
    3.0 / 2.0,
    2.0,
    3.0,
    4.0,
    8.0,
];

/// Shared test helpers: run an effect like the engine does.
#[cfg(test)]
pub(crate) mod testing {
    use musicer_engine_api::{
        AudioBuffer, Event, EventKind, ProcessConfig, ProcessContext, ProcessStatus, Processor,
        TransportInfo,
    };

    pub const SR: f64 = 48_000.0;
    pub const BLOCK: usize = 256;

    pub fn config() -> ProcessConfig {
        ProcessConfig {
            sample_rate: SR,
            max_block: 1024,
        }
    }

    pub fn transport() -> TransportInfo {
        TransportInfo {
            playing: true,
            bpm: 120.0,
            sample_rate: SR,
            ..Default::default()
        }
    }

    /// Processes `left`/`right` in blocks and returns the output and the
    /// status of the last block. Allocation on the audio path panics.
    pub fn run(
        p: &mut dyn Processor,
        left: &[f32],
        right: &[f32],
        events: &[(u32, u32, f32)],
    ) -> (Vec<f32>, Vec<f32>, ProcessStatus) {
        let mut input = AudioBuffer::new(2, BLOCK);
        let mut output = AudioBuffer::new(2, BLOCK);
        let mut out_l = Vec::with_capacity(left.len());
        let mut out_r = Vec::with_capacity(left.len());
        let mut status = ProcessStatus::Continue;
        let mut evs: Vec<Event> = Vec::with_capacity(events.len());
        let transport = transport();
        let mut pos = 0;
        while pos < left.len() {
            let n = BLOCK.min(left.len() - pos);
            input.channel_mut(0)[..n].copy_from_slice(&left[pos..pos + n]);
            input.channel_mut(1)[..n].copy_from_slice(&right[pos..pos + n]);
            evs.clear();
            for &(at, index, value) in events {
                let at = at as usize;
                if at >= pos && at < pos + n {
                    evs.push(Event {
                        offset: (at - pos) as u32,
                        kind: EventKind::Param { index, value },
                    });
                }
            }
            evs.sort_unstable_by_key(|e| e.offset);
            let mut ctx = ProcessContext {
                input: &input,
                output: &mut output,
                events: &evs,
                transport: &transport,
                frames: n,
            };
            status = assert_no_alloc::assert_no_alloc(|| p.process(&mut ctx));
            out_l.extend_from_slice(&output.channel(0)[..n]);
            out_r.extend_from_slice(&output.channel(1)[..n]);
            pos += n;
        }
        (out_l, out_r, status)
    }

    /// CPU time this thread has used, in seconds. Unlike wall-clock time
    /// it does not grow while other tests keep the cores busy.
    pub fn thread_cpu_seconds() -> f64 {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `ts` is a valid, writable timespec.
        let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
        assert_eq!(rc, 0, "clock_gettime failed");
        ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9
    }

    pub fn sine(hz: f32, seconds: f32, amp: f32) -> Vec<f32> {
        let n = (seconds * SR as f32) as usize;
        (0..n)
            .map(|i| amp * (std::f32::consts::TAU * hz * i as f32 / SR as f32).sin())
            .collect()
    }

    pub fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    pub fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    }

    pub fn db(x: f32) -> f32 {
        20.0 * x.max(1e-12).log10()
    }

    /// A white-noise burst followed by silence.
    pub fn burst(on: f32, total: f32) -> Vec<f32> {
        let mut rng = musicer_dsp::Rng::new(7);
        let n = (total * SR as f32) as usize;
        let k = (on * SR as f32) as usize;
        (0..n)
            .map(|i| if i < k { 0.5 * rng.bipolar() } else { 0.0 })
            .collect()
    }

    /// Feeds every option and random values to a processor and checks the
    /// output stays finite and bounded.
    pub fn survives_random_settings(
        make: fn() -> Box<dyn Processor>,
        params: &'static [musicer_engine_api::ParamDesc],
    ) {
        let mut rng = musicer_dsp::Rng::new(11);
        let noise: Vec<f32> = (0..BLOCK * 8).map(|_| 0.7 * rng.bipolar()).collect();
        for round in 0..40 {
            let mut p = make();
            for (i, _) in params.iter().enumerate() {
                p.set_param(i as u32, rng.unit());
            }
            p.activate(&config());
            let mut events: Vec<(u32, u32, f32)> = Vec::new();
            for i in 0..params.len() {
                if rng.unit() < 0.3 {
                    let at = (rng.unit() * noise.len() as f32) as u32;
                    events.push((at, i as u32, rng.unit()));
                }
            }
            let (l, r, _) = run(p.as_mut(), &noise, &noise, &events);
            for v in l.iter().chain(&r) {
                assert!(v.is_finite() && v.abs() < 64.0, "round {round}: {v}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;

    /// Each effect, with its defaults, must take a small share of one core.
    #[test]
    #[cfg_attr(debug_assertions, ignore = "timing needs a release build")]
    fn effects_are_cheap() {
        let mut rng = musicer_dsp::Rng::new(5);
        let seconds = 10.0;
        let noise: Vec<f32> = (0..(seconds * SR) as usize)
            .map(|_| 0.5 * rng.bipolar())
            .collect();
        for desc in crate::descriptors()
            .iter()
            .filter(|d| d.role == musicer_engine_api::DeviceRole::Effect)
        {
            let mut p = crate::create(desc.type_id).unwrap();
            p.activate(&config());
            let t = thread_cpu_seconds();
            run(p.as_mut(), &noise, &noise, &[]);
            let share = (thread_cpu_seconds() - t) / seconds;
            println!("{}: {:.2} % of real time", desc.name, share * 100.0);
            assert!(share < 0.03, "{}: {share}", desc.name);
        }
    }
}
