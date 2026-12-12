//! A process-wide gate shared by all Pixiv HTTP clients, regardless of Job or account.
use std::{
    sync::{Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

pub struct RequestLimiter {
    interval: Duration,
    last_finished: Mutex<Option<Instant>>,
}
pub struct RequestPermit<'a>(MutexGuard<'a, Option<Instant>>);
impl RequestLimiter {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_finished: Mutex::new(None),
        }
    }
    /// Keep the permit until the response body is read, including error paths.
    /// Waiting uses no database connection and never reserves future burst slots.
    pub fn acquire(&self) -> RequestPermit<'_> {
        let last = self.last_finished.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(finished) = *last {
            let wait = self.interval.saturating_sub(finished.elapsed());
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
        }
        RequestPermit(last)
    }
}
impl Drop for RequestPermit<'_> {
    fn drop(&mut self) {
        *self.0 = Some(Instant::now());
    }
}
static PIXIV_LIMITER: OnceLock<RequestLimiter> = OnceLock::new();
/// Called once on startup, before any network clients are used.
pub fn configure_pixiv(interval_ms: u64) -> Result<(), &'static str> {
    if !(100..=60_000).contains(&interval_ms) {
        return Err("Pixiv request interval must be 100–60000 ms");
    }
    PIXIV_LIMITER
        .set(RequestLimiter::new(Duration::from_millis(interval_ms)))
        .map_err(|_| "Pixiv request limiter already initialized")
}
pub fn pixiv() -> &'static RequestLimiter {
    PIXIV_LIMITER.get_or_init(|| RequestLimiter::new(Duration::from_secs(3)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};
    #[test]
    fn concurrent_clients_wait_after_completion_without_overlapping() {
        let interval = Duration::from_millis(12);
        let limiter = Arc::new(RequestLimiter::new(interval));
        let barrier = Arc::new(Barrier::new(4));
        let events = Arc::new(Mutex::new(Vec::new()));
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let (limiter, barrier, events) = (limiter.clone(), barrier.clone(), events.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    let permit = limiter.acquire();
                    let start = Instant::now();
                    std::thread::sleep(Duration::from_millis(3));
                    let finish = Instant::now();
                    events.lock().unwrap().push((start, finish));
                    drop(permit);
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 4);
        for pair in events.windows(2) {
            assert!(pair[1].0.duration_since(pair[0].1) >= interval);
        }
    }
    #[test]
    fn failed_requests_also_delay_the_next_attempt() {
        let limiter = RequestLimiter::new(Duration::from_millis(10));
        let fail = || -> Result<(), ()> {
            let _permit = limiter.acquire();
            Err(())
        };
        assert!(fail().is_err());
        let finished = limiter.last_finished.lock().unwrap().unwrap();
        let _permit = limiter.acquire();
        assert!(finished.elapsed() >= Duration::from_millis(10));
    }
    #[test]
    fn all_production_transports_share_one_gate() {
        assert!(std::ptr::eq(pixiv(), pixiv()));
    }
}
