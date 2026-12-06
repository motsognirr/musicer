//! Deferred deallocation for the audio thread (spec §8.3).
//!
//! The audio thread must never free memory. Anything it retires (an old
//! render plan, replaced sequence data) is sent here and dropped on a
//! low-priority thread instead.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

/// Anything the audio thread hands back for dropping.
pub type Garbage = Box<dyn Send>;

/// Audio-thread end of the queue.
pub struct GcSender {
    producer: rtrb::Producer<Garbage>,
    leaked: Arc<AtomicU64>,
}

/// Collector end of the queue, drained on a normal-priority thread.
pub struct GcCollector {
    consumer: rtrb::Consumer<Garbage>,
    leaked: Arc<AtomicU64>,
}

pub fn gc_queue(capacity: usize) -> (GcSender, GcCollector) {
    let (producer, consumer) = rtrb::RingBuffer::new(capacity);
    let leaked = Arc::new(AtomicU64::new(0));
    (
        GcSender {
            producer,
            leaked: leaked.clone(),
        },
        GcCollector { consumer, leaked },
    )
}

impl GcSender {
    /// Hands `garbage` to the collector. Real-time safe.
    ///
    /// If the queue is full the object is leaked rather than freed here:
    /// a small leak is better than a dropout. The leak is counted.
    pub fn retire(&mut self, garbage: Garbage) {
        if let Err(rtrb::PushError::Full(g)) = self.producer.push(garbage) {
            std::mem::forget(g);
            self.leaked.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl GcCollector {
    /// Drops everything currently queued. Returns how many objects were dropped.
    pub fn collect(&mut self) -> usize {
        let mut n = 0;
        while let Ok(g) = self.consumer.pop() {
            drop(g);
            n += 1;
        }
        n
    }

    /// Number of objects leaked because the queue was full.
    pub fn leaked(&self) -> u64 {
        self.leaked.load(Ordering::Relaxed)
    }

    /// Runs the collector on its own thread until the returned handle is stopped.
    pub fn spawn(mut self, interval: Duration) -> GcThread {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let handle = std::thread::Builder::new()
            .name("musicer-gc".into())
            .spawn(move || {
                while !stop2.load(Ordering::Relaxed) {
                    self.collect();
                    std::thread::sleep(interval);
                }
                self.collect();
            })
            .expect("failed to spawn GC thread");
        GcThread {
            stop,
            handle: Some(handle),
        }
    }
}

/// Handle to a running collector thread; stops and joins it on drop.
pub struct GcThread {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for GcThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DropFlag(Arc<AtomicU64>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn retired_objects_are_dropped_by_the_collector() {
        let drops = Arc::new(AtomicU64::new(0));
        let (mut tx, mut rx) = gc_queue(4);
        tx.retire(Box::new(DropFlag(drops.clone())));
        tx.retire(Box::new(DropFlag(drops.clone())));
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        assert_eq!(rx.collect(), 2);
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn full_queue_leaks_instead_of_dropping() {
        let drops = Arc::new(AtomicU64::new(0));
        let (mut tx, rx) = gc_queue(1);
        tx.retire(Box::new(DropFlag(drops.clone())));
        tx.retire(Box::new(DropFlag(drops.clone())));
        assert_eq!(
            drops.load(Ordering::Relaxed),
            0,
            "nothing dropped on the sender side"
        );
        assert_eq!(rx.leaked(), 1);
    }
}
