//! Real-time scheduling for threads Musicer creates itself (spec §8.3).
//! JACK and PipeWire make their own callback thread real-time.

/// Asks for `SCHED_FIFO` at `priority` (1–99) for the calling thread.
/// Fails without `RLIMIT_RTPRIO` permission; rtkit support comes later.
pub fn set_realtime_priority(priority: i32) -> Result<(), String> {
    let param = libc::sched_param {
        sched_priority: priority,
    };
    // SAFETY: plain syscall wrapper on the calling thread with a valid,
    // initialized sched_param.
    let rc = unsafe { libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_FIFO, &param) };
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(rc).to_string())
    }
}
