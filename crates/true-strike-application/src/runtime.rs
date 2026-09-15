//! Adapters for asynchronous runtime and blocking-task scheduling.

use std::thread::{self, ThreadId};
use tokio::sync::oneshot;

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
