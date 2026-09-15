//! Non-production qualification, report checking, and probe support.

use std::time::Duration;

use tokio::sync::{oneshot, watch};

#[cfg(feature = "shape-qualification")]
pub mod qualification;
#[cfg(feature = "shape-qualification")]
pub mod qualification_runtime;
#[cfg(feature = "shape-qualification")]
pub mod report_check;

/// Creates a bounded, replacement-style latest-value channel for runtime probes.
#[must_use]
pub fn latest_value_channel(initial: u64) -> (watch::Sender<u64>, watch::Receiver<u64>) {
    watch::channel(initial)
}

/// Produces increasing probe samples until every receiver has been dropped.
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

/// Completes a probe request through a reliable one-shot channel.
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
}
