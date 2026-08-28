//! Distinct business UTC and process-local monotonic time boundaries.

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UtcTimestamp {
    pub unix_seconds: i64,
    pub nanosecond: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidNanosecond;

impl UtcTimestamp {
    pub const fn new(unix_seconds: i64, nanosecond: u32) -> Result<Self, InvalidNanosecond> {
        if nanosecond >= 1_000_000_000 {
            return Err(InvalidNanosecond);
        }
        Ok(Self {
            unix_seconds,
            nanosecond,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UtcClockError {
    OutOfRange,
}

pub trait UtcClock: Send + Sync {
    fn now(&self) -> Result<UtcTimestamp, UtcClockError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemUtcClock;

impl UtcClock for SystemUtcClock {
    fn now(&self) -> Result<UtcTimestamp, UtcClockError> {
        system_time_to_utc(SystemTime::now())
    }
}

fn system_time_to_utc(time: SystemTime) -> Result<UtcTimestamp, UtcClockError> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(value) => UtcTimestamp::new(
            i64::try_from(value.as_secs()).map_err(|_| UtcClockError::OutOfRange)?,
            value.subsec_nanos(),
        )
        .map_err(|_| UtcClockError::OutOfRange),
        Err(error) => {
            let before = error.duration();
            let seconds = i64::try_from(before.as_secs()).map_err(|_| UtcClockError::OutOfRange)?;
            if before.subsec_nanos() == 0 {
                UtcTimestamp::new(-seconds, 0).map_err(|_| UtcClockError::OutOfRange)
            } else {
                UtcTimestamp::new(
                    seconds
                        .checked_add(1)
                        .ok_or(UtcClockError::OutOfRange)?
                        .neg(),
                    1_000_000_000 - before.subsec_nanos(),
                )
                .map_err(|_| UtcClockError::OutOfRange)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct MonotonicInstant(Duration);

impl MonotonicInstant {
    pub const fn checked_add(self, duration: Duration) -> Option<Self> {
        match self.0.checked_add(duration) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn elapsed_since_origin(self) -> Duration {
        self.0
    }
}

pub trait MonotonicClock: Send + Sync {
    fn now(&self) -> MonotonicInstant;
}

pub type DeadlineFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

pub trait DeadlineTimer: Send + Sync {
    fn wait_until(&self, deadline: MonotonicInstant) -> DeadlineFuture;
}

#[derive(Clone, Debug)]
pub struct SystemTimeDriver {
    origin: Instant,
}

impl SystemTimeDriver {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemTimeDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl MonotonicClock for SystemTimeDriver {
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant(self.origin.elapsed())
    }
}

impl DeadlineTimer for SystemTimeDriver {
    fn wait_until(&self, deadline: MonotonicInstant) -> DeadlineFuture {
        let target = self.origin + deadline.0;
        Box::pin(async move { tokio::time::sleep_until(target.into()).await })
    }
}

#[derive(Clone, Debug)]
pub struct ManualTimeDriver {
    state: Arc<ManualState>,
}

#[derive(Debug)]
struct ManualState {
    now: Mutex<Duration>,
    changed: tokio::sync::Notify,
}

impl ManualTimeDriver {
    pub fn new() -> Self {
        Self {
            state: Arc::new(ManualState {
                now: Mutex::new(Duration::ZERO),
                changed: tokio::sync::Notify::new(),
            }),
        }
    }

    pub fn advance(&self, duration: Duration) {
        let mut now = self.state.now.lock().expect("manual clock mutex poisoned");
        *now = now
            .checked_add(duration)
            .expect("manual clock space exhausted");
        drop(now);
        self.state.changed.notify_waiters();
    }
}

impl Default for ManualTimeDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl MonotonicClock for ManualTimeDriver {
    fn now(&self) -> MonotonicInstant {
        MonotonicInstant(*self.state.now.lock().expect("manual clock mutex poisoned"))
    }
}

impl DeadlineTimer for ManualTimeDriver {
    fn wait_until(&self, deadline: MonotonicInstant) -> DeadlineFuture {
        let driver = self.clone();
        Box::pin(async move {
            loop {
                let notified = driver.state.changed.notified();
                if driver.now() >= deadline {
                    return;
                }
                notified.await;
            }
        })
    }
}

trait NegI64 {
    fn neg(self) -> Self;
}
impl NegI64 for i64 {
    fn neg(self) -> Self {
        -self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_rejects_invalid_nanoseconds() {
        assert!(UtcTimestamp::new(0, 999_999_999).is_ok());
        assert_eq!(UtcTimestamp::new(0, 1_000_000_000), Err(InvalidNanosecond));
    }

    #[test]
    fn time_before_epoch_is_normalized() {
        let value = system_time_to_utc(UNIX_EPOCH - Duration::from_millis(250)).unwrap();
        assert_eq!(value, UtcTimestamp::new(-1, 750_000_000).unwrap());
    }

    #[tokio::test]
    async fn manual_deadline_never_completes_early() {
        let driver = ManualTimeDriver::new();
        let deadline = driver.now().checked_add(Duration::from_secs(5)).unwrap();
        let waiter = tokio::spawn({
            let driver = driver.clone();
            async move { driver.wait_until(deadline).await }
        });

        tokio::task::yield_now().await;
        driver.advance(Duration::from_secs(4));
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        driver.advance(Duration::from_secs(1));
        waiter.await.unwrap();
    }
}
