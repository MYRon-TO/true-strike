        use super::*;

        #[tokio::test]
        async fn accepted_commits_running_before_response_and_busy_has_no_worker_side_effect() {
            let worker = Arc::new(MockWorker::default());
            let time = Arc::new(ManualTimeDriver::new());
            let handle = spawn_with_worker(
                worker.clone(),
                Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
                time.clone(),
                time,
                Duration::from_secs(30),
                Duration::from_secs(10),
            );
            let session = ModeSessionIdGenerator::new().next();
            let accepted = handle.client.submit(request(session)).await;
            let metadata = match accepted {
                SubmitInspectionResponse::Accepted(value) => value,
                other => panic!("unexpected response: {other:?}"),
            };
            assert_eq!(metadata.inspection_id().get(), 1);
            assert_eq!(metadata.started_at(), UtcTimestamp::new(42, 7).unwrap());
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(metadata.clone())
            );
            assert_eq!(worker.0.lock().unwrap().len(), 1);

            let rejected = request(session);
            let frame = Arc::downgrade(&rejected.frame);
            assert_eq!(
                handle.client.submit(rejected).await,
                SubmitInspectionResponse::Busy(metadata)
            );
            assert_eq!(worker.0.lock().unwrap().len(), 1);
            assert!(frame.upgrade().is_none());
            handle.driver.abort();
        }
