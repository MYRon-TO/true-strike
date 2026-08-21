        use super::*;

        #[tokio::test]
        async fn return_home_matches_session_and_first_reason_remains_fixed() {
            let (handle, _, time) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let sessions = ModeSessionIdGenerator::new();
            let session = sessions.next();
            let other_session = sessions.next();
            let metadata = match handle.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(value) => value,
                other => panic!("unexpected response: {other:?}"),
            };
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: other_session,
                });
            tokio::task::yield_now().await;
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(metadata.clone())
            );
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            let expected =
                InspectionActorProjection::Cancelling(metadata, CancellationReason::ReturnHome);
            yield_until_projection(&handle.client, &expected).await;
            time.advance(Duration::from_secs(5));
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
        async fn shutdown_is_immediate_when_idle_and_is_first_reason_when_running() {
            let (idle, _, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            assert_eq!(
                idle.client
                    .cancel_current_for_shutdown(CancelCurrentForShutdown)
                    .await,
                CancelCurrentForShutdownResponse::InspectionBecameIdle(None)
            );
            idle.driver.abort();

            let (running, _, time) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let session = ModeSessionIdGenerator::new().next();
            let metadata = match running.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(value) => value,
                other => panic!("unexpected response: {other:?}"),
            };
            let waiter = tokio::spawn({
                let client = running.client.clone();
                async move {
                    client
                        .cancel_current_for_shutdown(CancelCurrentForShutdown)
                        .await
                }
            });
            let expected =
                InspectionActorProjection::Cancelling(metadata, CancellationReason::Shutdown);
            yield_until_projection(&running.client, &expected).await;
            time.advance(Duration::from_secs(1));
            running
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            tokio::task::yield_now().await;
            assert_eq!(*running.client.projection().borrow(), expected);
            assert!(!waiter.is_finished());
            waiter.abort();
            running.driver.abort();
        }
