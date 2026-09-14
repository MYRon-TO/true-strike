use super::*;

#[tokio::test]
async fn execution_timer_never_fires_early_and_timeout_starts_cancellation() {
    let (handle, worker, time) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
    let session = ModeSessionIdGenerator::new().next();
    let metadata = match handle.client.submit(request(session)).await {
        SubmitInspectionResponse::Accepted(value) => value,
        other => panic!("unexpected response: {other:?}"),
    };

    time.advance(Duration::from_secs(29));
    tokio::task::yield_now().await;
    assert_eq!(
        *handle.client.projection().borrow(),
        InspectionActorProjection::Running(metadata.clone())
    );
    time.advance(Duration::from_secs(1));
    let expected = InspectionActorProjection::Cancelling(metadata, CancellationReason::Timeout);
    yield_until_projection(&handle.client, &expected).await;
    assert!(worker.0.lock().unwrap()[0].cancellation.is_cancelled());
    handle
        .client
        .cancel_for_session(CancelInspectionForSession {
            mode_session_id: session,
        });
    let shutdown = tokio::spawn({
        let client = handle.client.clone();
        async move {
            client
                .cancel_current_for_shutdown(CancelCurrentForShutdown)
                .await
        }
    });
    tokio::task::yield_now().await;
    assert_eq!(*handle.client.projection().borrow(), expected);
    assert!(!shutdown.is_finished());
    shutdown.abort();
    handle.driver.abort();
}

#[tokio::test]
async fn timeout_busy_and_session_cancellation_keep_original_identity_and_first_reason() {
    let (handle, worker, time) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
    let sessions = ModeSessionIdGenerator::new();
    let active_session = sessions.next();
    let new_session = sessions.next();
    let metadata = match handle.client.submit(request(active_session)).await {
        SubmitInspectionResponse::Accepted(value) => value,
        other => panic!("unexpected response: {other:?}"),
    };

    assert_eq!(
        handle.client.submit(request(new_session)).await,
        SubmitInspectionResponse::Busy(metadata.clone())
    );
    time.advance(Duration::from_secs(30));
    let expected =
        InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::Timeout);
    yield_until_projection(&handle.client, &expected).await;
    assert!(worker.0.lock().unwrap()[0].cancellation.is_cancelled());

    handle
        .client
        .cancel_for_session(CancelInspectionForSession {
            mode_session_id: new_session,
        });
    tokio::task::yield_now().await;
    assert_eq!(*handle.client.projection().borrow(), expected);
    assert_eq!(
        handle.client.submit(request(new_session)).await,
        SubmitInspectionResponse::Busy(metadata.clone())
    );

    handle
        .client
        .cancel_for_session(CancelInspectionForSession {
            mode_session_id: active_session,
        });
    tokio::task::yield_now().await;
    assert_eq!(*handle.client.projection().borrow(), expected);
    assert_eq!(
        metadata.inspection_id(),
        worker.0.lock().unwrap()[0].metadata.inspection_id()
    );
    handle.driver.abort();
}

#[tokio::test]
async fn cancellation_deadline_is_measured_from_first_cancellation() {
    let (handle, _, time) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
    let session = ModeSessionIdGenerator::new().next();
    let metadata = match handle.client.submit(request(session)).await {
        SubmitInspectionResponse::Accepted(value) => value,
        other => panic!("unexpected response: {other:?}"),
    };
    time.advance(Duration::from_secs(4));
    handle
        .client
        .cancel_for_session(CancelInspectionForSession {
            mode_session_id: session,
        });
    let expected = InspectionActorProjection::Cancelling(metadata, CancellationReason::ReturnHome);
    yield_until_projection(&handle.client, &expected).await;
    time.advance(Duration::from_secs(9));
    tokio::task::yield_now().await;
    assert!(!handle.driver.is_finished());
    time.advance(Duration::from_secs(1));
    for _ in 0..20 {
        if handle.driver.is_finished() {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(handle.driver.await.is_err());
}
