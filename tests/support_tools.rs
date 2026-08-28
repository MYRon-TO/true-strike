mod support;

#[test]
fn small_rgb_helpers_produce_compact_known_pixels() {
    let solid = support::solid_rgb(2, 2, [1, 2, 3]);
    assert_eq!(solid.pixels, vec![1, 2, 3, 1, 2, 3, 1, 2, 3, 1, 2, 3]);

    let coordinates = support::rgb_by_coordinate(2, 2, |x, y| [x as u8, y as u8, 9]);
    assert_eq!(coordinates.pixels, vec![0, 0, 9, 1, 0, 9, 0, 1, 9, 1, 1, 9]);
}

#[test]
fn utf8_helper_writes_into_temporary_directory() {
    let directory = support::temp_directory();
    let path = directory.path().join("config.json");
    support::write_utf8(&path, "配置").unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "配置");
}

#[tokio::test]
async fn shutdown_barrier_requires_explicit_release() {
    let barrier = support::ShutdownBarrier::new();
    let checkpoint = tokio::spawn({
        let barrier = barrier.clone();
        async move { barrier.checkpoint().await }
    });

    barrier.wait_until_reached().await;
    assert!(!checkpoint.is_finished());
    barrier.release();
    checkpoint.await.unwrap();
}

#[test]
fn drop_probe_records_resource_release() {
    let (probe, token) = support::DropProbe::new();
    assert_eq!(probe.drop_count(), 0);
    drop(token);
    assert_eq!(probe.drop_count(), 1);
}

#[tokio::test]
async fn manual_completion_controls_confirmation_and_channel_close() {
    let (confirmation, receiver) = support::manual_shutdown_completion();
    confirmation.complete("closed");
    assert_eq!(receiver.await.unwrap(), "closed");

    let (closed_source, closed_receiver) = support::manual_shutdown_completion::<()>();
    closed_source.close();
    assert!(closed_receiver.await.is_err());
}

#[tokio::test]
async fn manual_deadline_does_not_complete_before_monotonic_deadline() {
    use std::time::Duration;

    use true_strike::domain::time::{DeadlineTimer, ManualTimeDriver, MonotonicClock};

    let time = ManualTimeDriver::new();
    let deadline = time.now().checked_add(Duration::from_secs(5)).unwrap();
    let waiter = tokio::spawn({
        let time = time.clone();
        async move { time.wait_until(deadline).await }
    });

    tokio::task::yield_now().await;
    time.advance(Duration::from_secs(4));
    tokio::task::yield_now().await;
    assert!(!waiter.is_finished());
    time.advance(Duration::from_secs(1));
    waiter.await.unwrap();
}
