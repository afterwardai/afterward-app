//! The last result of an expensive read, shared by everyone who asks for it.
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

/// Raised when something was removed, so no older reading is handed out again.
static ERASED: AtomicU64 = AtomicU64::new(0);
pub fn forget_all() {
    ERASED.fetch_add(1, SeqCst);
}

struct Held<T> {
    value: Arc<T>,
    at: Instant,
    erased: u64,
}

pub struct Recent<T> {
    fresh: Duration,
    usable: Duration,
    held: Mutex<Option<Held<T>>>,
    /// Held while reading, so two callers never read the same thing side by side.
    reading: Mutex<()>,
    behind: AtomicBool,
}

impl<T: Send + Sync + 'static> Recent<T> {
    pub fn new(fresh: Duration, usable: Duration) -> Self {
        Recent { fresh, usable, held: Mutex::new(None), reading: Mutex::new(()), behind: AtomicBool::new(false) }
    }

    /// The value, with its age, unless something was removed since it was read.
    fn peek(&self) -> Option<(Arc<T>, Duration)> {
        let held = self.held.lock().unwrap();
        held.as_ref().filter(|h| h.erased == ERASED.load(SeqCst)).map(|h| (h.value.clone(), h.at.elapsed()))
    }

    /// Reads now, unless someone else just did while we waited our turn.
    fn read(&self, load: &impl Fn() -> T) -> Arc<T> {
        let _turn = self.reading.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((value, age)) = self.peek() {
            if age < self.fresh {
                return value;
            }
        }
        let erased = ERASED.load(SeqCst);
        let value = Arc::new(load());
        *self.held.lock().unwrap() = Some(Held { value: value.clone(), at: Instant::now(), erased });
        value
    }

    pub fn get(&'static self, load: impl Fn() -> T + Send + 'static) -> Arc<T> {
        match self.peek() {
            Some((value, age)) if age < self.fresh => value,
            Some((value, age)) if age < self.usable => {
                if !self.behind.swap(true, SeqCst) {
                    std::thread::spawn(move || {
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.read(&load)));
                        self.behind.store(false, SeqCst);
                    });
                }
                value
            }
            _ => self.read(&load),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn callers_share_one_reading_and_an_old_one_is_replaced_behind_them() {
        use std::sync::atomic::AtomicBool;
        static READS: AtomicUsize = AtomicUsize::new(0);
        // The second reading waits here, so "the old value comes back at once" is proven by the call
        // returning at all, not by a stopwatch that a busy machine can fail.
        static OPEN: AtomicBool = AtomicBool::new(false);
        let cache: &'static Recent<usize> = Box::leak(Box::new(Recent::new(Duration::from_millis(400), Duration::from_secs(60))));
        let load = || {
            if READS.load(SeqCst) >= 1 {
                while !OPEN.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            std::thread::sleep(Duration::from_millis(20));
            READS.fetch_add(1, SeqCst) + 1
        };
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(move || assert_eq!(*cache.get(load), 1));
            }
        });
        assert_eq!(READS.load(SeqCst), 1, "eight callers, one reading");
        std::thread::sleep(Duration::from_millis(450));
        assert_eq!(*cache.get(load), 1, "the old value comes back without waiting for the new reading");
        assert_eq!(READS.load(SeqCst), 1, "the new reading has not finished yet");
        OPEN.store(true, SeqCst);
        let deadline = Instant::now() + Duration::from_secs(30);
        while *cache.get(load) != 2 {
            assert!(Instant::now() < deadline, "the new reading never arrived");
            std::thread::sleep(Duration::from_millis(5));
        }
        forget_all();
        assert_eq!(*cache.get(load), 3, "after a removal nothing old is handed out");
    }
}
