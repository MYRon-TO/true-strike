        use super::*;

        #[tokio::test]
        async fn idle_close_is_idempotent_and_releases_driver_and_channels() {
            let (mut handle, _, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let client = handle.client.clone();
            let projection = client.projection();

            let first = tokio::spawn({
                let client = client.clone();
                async move { client.close().await }
            });
            let second = tokio::spawn({
                let client = client.clone();
                async move { client.close().await }
            });
            assert_eq!(first.await.unwrap(), InspectionActorClosed);
            assert_eq!(second.await.unwrap(), InspectionActorClosed);
            assert_eq!(client.close().await, InspectionActorClosed);
            handle
                .driver
                .await
                .expect("closed actor driver must exit normally");
            assert!(projection.has_changed().is_err());
            assert!(handle.events.recv().await.is_none());

            let submit_after_close = tokio::spawn(async move {
                client
                    .submit(request(ModeSessionIdGenerator::new().next()))
                    .await
            });
            assert!(submit_after_close.await.is_err());
        }

        #[tokio::test]
        async fn close_while_running_panics_instead_of_confirming() {
            let (handle, _, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await;

            let client = handle.client.clone();
            let first = tokio::spawn({
                let client = client.clone();
                async move { client.close().await }
            });
            let second = tokio::spawn({
                let client = client.clone();
                async move { client.close().await }
            });
            assert!(first.await.is_err());
            assert!(second.await.is_err());
            assert!(handle.driver.await.is_err());
            assert!(
                tokio::spawn(async move { client.close().await })
                    .await
                    .is_err()
            );
        }

        #[tokio::test]
        async fn close_while_cancelling_panics_instead_of_confirming() {
            let (handle, _, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let session = ModeSessionIdGenerator::new().next();
            let metadata = match handle.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            yield_until_projection(
                &handle.client,
                &InspectionActorProjection::Cancelling(metadata, CancellationReason::ReturnHome),
            )
            .await;

            let close = tokio::spawn({
                let client = handle.client.clone();
                async move { client.close().await }
            });
            assert!(close.await.is_err());
            assert!(handle.driver.await.is_err());
        }
