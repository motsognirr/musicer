//! Flush-to-zero for the duration of an audio callback (spec §8.8).
//!
//! Denormal floats are extremely slow on most CPUs and appear in decaying
//! filters and envelopes. The guard sets FTZ/DAZ (x86_64) or FZ (aarch64)
//! and restores the previous mode when dropped.

pub struct DenormalGuard {
    #[cfg_attr(
        not(any(target_arch = "x86_64", target_arch = "aarch64")),
        allow(dead_code)
    )]
    saved: u64,
}

impl DenormalGuard {
    #[cfg(target_arch = "x86_64")]
    pub fn new() -> Self {
        let mut csr: u32 = 0;
        // SAFETY: stmxcsr/ldmxcsr only read and write the SSE control
        // register; setting FTZ (bit 15) and DAZ (bit 6) affects only how
        // this thread rounds tiny floats.
        unsafe {
            std::arch::asm!("stmxcsr [{}]", in(reg) &mut csr, options(nostack));
            let new = csr | (1 << 15) | (1 << 6);
            std::arch::asm!("ldmxcsr [{}]", in(reg) &new, options(nostack, readonly));
        }
        Self { saved: csr as u64 }
    }

    #[cfg(target_arch = "aarch64")]
    pub fn new() -> Self {
        let fpcr: u64;
        // SAFETY: reads and writes the floating-point control register;
        // setting FZ (bit 24) affects only this thread's denormal handling.
        unsafe {
            std::arch::asm!("mrs {}, fpcr", out(reg) fpcr, options(nomem, nostack));
            std::arch::asm!("msr fpcr, {}", in(reg) fpcr | (1 << 24), options(nomem, nostack));
        }
        Self { saved: fpcr }
    }

    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    pub fn new() -> Self {
        Self { saved: 0 }
    }
}

impl Default for DenormalGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DenormalGuard {
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: restores the value read in `new`.
        unsafe {
            let csr = self.saved as u32;
            std::arch::asm!("ldmxcsr [{}]", in(reg) &csr, options(nostack, readonly));
        }
        #[cfg(target_arch = "aarch64")]
        // SAFETY: restores the value read in `new`.
        unsafe {
            std::arch::asm!("msr fpcr, {}", in(reg) self.saved, options(nomem, nostack));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denormals_flush_inside_the_guard_only() {
        let tiny = std::hint::black_box(f32::MIN_POSITIVE);
        let half = std::hint::black_box(0.5f32);
        assert!(tiny * half > 0.0, "denormal result without the guard");
        {
            let _g = DenormalGuard::new();
            assert_eq!(std::hint::black_box(tiny) * std::hint::black_box(half), 0.0);
        }
        assert!(
            std::hint::black_box(tiny) * std::hint::black_box(half) > 0.0,
            "restored"
        );
    }
}
