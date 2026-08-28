//! Adapters for asynchronous runtime and blocking-task scheduling.

use std::thread::{self, ThreadId};
use std::time::Duration;

use tokio::sync::{oneshot, watch};

/// Creates a bounded, replacement-style latest-value channel.
#[must_use]
pub fn latest_value_channel(initial: u64) -> (watch::Sender<u64>, watch::Receiver<u64>) {
    watch::channel(initial)
}

/// Produces increasing samples until every receiver has been dropped.
pub async fn produce_samples(sender: watch::Sender<u64>, period: Duration) {
    let mut value = *sender.borrow();
    loop {
        tokio::time::sleep(period).await;
        value = value.wrapping_add(1);
        if sender.send(value).is_err() {
            break;
        }
    }
}

/// Completes a reliable one-shot request through a channel distinct from latest values.
pub async fn reliable_request(value: u64) -> Result<u64, ReliableRequestError> {
    let (sender, receiver) = oneshot::channel();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let _ = sender.send(value);
    });
    receiver
        .await
        .map_err(|_| ReliableRequestError::ResponseLost)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReliableRequestError {
    ResponseLost,
}

/// Evidence returned by work executed on a dedicated blocking thread.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlockingTaskReport<T> {
    pub value: T,
    pub thread_id: ThreadId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockingTaskError {
    WorkerPanicked,
    ResponseLost,
}

/// Runs blocking work on a dedicated OS thread, never on a GUI or Tokio worker thread.
pub async fn run_blocking<T, F>(work: F) -> Result<BlockingTaskReport<T>, BlockingTaskError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (sender, receiver) = oneshot::channel();
    thread::Builder::new()
        .name("true-strike-blocking".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .map(|value| BlockingTaskReport {
                    value,
                    thread_id: thread::current().id(),
                })
                .map_err(|_| BlockingTaskError::WorkerPanicked);
            let _ = sender.send(result);
        })
        .map_err(|_| BlockingTaskError::ResponseLost)?;

    receiver
        .await
        .map_err(|_| BlockingTaskError::ResponseLost)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn latest_value_replaces_intermediate_samples() {
        let (sender, mut receiver) = latest_value_channel(0);
        sender.send(1).unwrap();
        sender.send(2).unwrap();
        receiver.changed().await.unwrap();
        assert_eq!(*receiver.borrow_and_update(), 2);
    }

    #[tokio::test]
    async fn reliable_request_returns_its_response() {
        assert_eq!(reliable_request(41).await, Ok(41));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn blocking_work_uses_a_distinct_named_thread() {
        let caller = thread::current().id();
        let report = run_blocking(|| (thread::current().name().map(str::to_owned), 7))
            .await
            .unwrap();
        assert_ne!(report.thread_id, caller);
        assert_eq!(report.value, (Some("true-strike-blocking".into()), 7));
    }
}
