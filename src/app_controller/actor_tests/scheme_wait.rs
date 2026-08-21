        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn events_are_processed_and_successor_stays_queued_while_loading() {
            let gate = Arc::new(tokio::sync::Semaphore::new(0));
            let manager = SchemeManager::new(Arc::new(OperatorRegistry::formal()))
                .with_load_gate(Arc::clone(&gate));
            let (mut app, camera, barrier, projection, events) = controller_with_manager(manager);
            app.wait_until_running().await;
            app.snapshots.borrow_and_update();

            let client = app.client.clone();
            let entering = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("missing.json"))
                    .await
            });
            app.snapshots.changed().await.unwrap();
            app.snapshots.borrow_and_update();
            let client = app.client.clone();
            let queued = tokio::spawn(async move { client.return_home().await });

            let metadata = crate::inspection::message::InspectionMetadata::new(
                crate::domain::id::InspectionIdGenerator::new().next(),
                crate::domain::id::ModeSessionIdGenerator::new().next(),
                crate::inspection::message::InspectionKind::Production,
                crate::domain::id::FrameIdGenerator::new().next(),
                crate::domain::id::SchemeId::new("scheme").unwrap(),
                1,
                crate::domain::time::UtcTimestamp::new(1, 0).unwrap(),
            );
            events
                .send(InspectionEvent::InspectionTimedOut {
                    metadata: metadata.clone(),
                })
                .unwrap();
            // A filtered timeout intentionally publishes no snapshot. Drive an independently
            // observable projection change to prove the owner remained responsive while loading.
            projection
                .send(InspectionActorProjection::Running(metadata))
                .unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(matches!(
                app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Home
            ));
            assert!(matches!(
                app.snapshots.borrow().command_status,
                CommandStatus::Executing { .. }
            ));
            assert!(!queued.is_finished());

            gate.add_permits(1);
            assert!(matches!(
                entering.await.unwrap(),
                EnterProductionModeResponse::ConfigLoadFailed { .. }
            ));
            assert_eq!(queued.await.unwrap(), ReturnHomeResponse::ReturnedHome);

            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn scheme_manager_wait_task_panic_is_driver_fatal() {
            let gate = Arc::new(tokio::sync::Semaphore::new(0));
            gate.close();
            let manager =
                SchemeManager::new(Arc::new(OperatorRegistry::formal())).with_load_gate(gate);
            let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
            app.wait_until_running().await;

            let client = app.client.clone();
            let request = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("unused.json"))
                    .await
            });
            let driver_error = app.completion.await.expect_err("driver must fail fatally");
            assert!(driver_error.is_panic());
            assert!(request.await.unwrap_err().is_panic());

            barrier.release();
            camera.completion.abort();
        }
