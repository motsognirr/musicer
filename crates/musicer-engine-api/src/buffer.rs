/// Planar audio with a fixed capacity, allocated once off the audio thread.
#[derive(Clone, Debug)]
pub struct AudioBuffer {
    channels: Vec<Vec<f32>>,
}

impl AudioBuffer {
    pub fn new(channels: usize, capacity: usize) -> Self {
        Self {
            channels: vec![vec![0.0; capacity]; channels],
        }
    }

    pub fn num_channels(&self) -> usize {
        self.channels.len()
    }

    pub fn capacity(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    pub fn channel(&self, ch: usize) -> &[f32] {
        &self.channels[ch]
    }

    pub fn channel_mut(&mut self, ch: usize) -> &mut [f32] {
        &mut self.channels[ch]
    }

    /// Mutable access to two channels at once (e.g. left and right).
    pub fn stereo_mut(&mut self) -> (&mut [f32], &mut [f32]) {
        let (l, r) = self.channels.split_at_mut(1);
        (&mut l[0], &mut r[0])
    }

    /// Zeroes the first `frames` frames of every channel.
    pub fn clear(&mut self, frames: usize) {
        for ch in &mut self.channels {
            ch[..frames].fill(0.0);
        }
    }

    /// Adds the first `frames` frames of `other` into `self`.
    pub fn add_from(&mut self, other: &AudioBuffer, frames: usize) {
        for (dst, src) in self.channels.iter_mut().zip(&other.channels) {
            for (d, s) in dst[..frames].iter_mut().zip(&src[..frames]) {
                *d += *s;
            }
        }
    }

    /// Peak absolute value per channel over the first `frames` frames.
    pub fn peak(&self, ch: usize, frames: usize) -> f32 {
        self.channels[ch][..frames]
            .iter()
            .fold(0.0f32, |m, s| m.max(s.abs()))
    }

    pub fn is_silent(&self, frames: usize) -> bool {
        self.channels
            .iter()
            .all(|c| c[..frames].iter().all(|s| *s == 0.0))
    }
}
