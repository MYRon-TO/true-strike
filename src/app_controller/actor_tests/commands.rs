        use super::*;
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn executing_idle_response_order_and_increasing_sequences() {
            let gate = Arc::new(tokio::sync::Semaphore::new(0));
            let manager = SchemeManager::new(Arc::new(OperatorRegistry::formal()))
                .with_load_gate(Arc::clone(&gate));
            let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
            app.wait_until_running().await;
            app.snapshots.borrow_and_update();

            let client = app.client.clone();
            let response = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("missing-one.json"))
                    .await
            });
            app.snapshots.changed().await.unwrap();
            let first = match app.snapshots.borrow_and_update().command_status {
                CommandStatus::Executing { command_seq, .. } => command_seq,
                status => panic!("expected Executing, got {status:?}"),
            };
            gate.add_permits(1);
            assert!(matches!(
                response.await.unwrap(),
                EnterProductionModeResponse::ConfigLoadFailed { .. }
            ));
            assert_eq!(
                app.snapshots.borrow_and_update().command_status,
                CommandStatus::Idle
            );

            let client = app.client.clone();
            let response = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("missing-two.json"))
                    .await
            });
            app.snapshots.changed().await.unwrap();
            let second = match app.snapshots.borrow_and_update().command_status {
                CommandStatus::Executing { command_seq, .. } => command_seq,
                status => panic!("expected Executing, got {status:?}"),
            };
            assert!(second > first);
            gate.add_permits(1);
            assert!(matches!(
                response.await.unwrap(),
                EnterProductionModeResponse::ConfigLoadFailed { .. }
            ));
            assert_eq!(app.snapshots.borrow().command_status, CommandStatus::Idle);
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn unfinished_command_prevents_fifo_successor_from_starting() {
            let gate = Arc::new(tokio::sync::Semaphore::new(0));
            let manager = SchemeManager::new(Arc::new(OperatorRegistry::formal()))
                .with_load_gate(Arc::clone(&gate));
            let (mut app, camera, barrier, _projection, _events) = controller_with_manager(manager);
            app.wait_until_running().await;
            app.snapshots.borrow_and_update();
            let client = app.client.clone();
            let current = tokio::spawn(async move {
                client
                    .enter_production_mode(PathBuf::from("scheme.json"))
                    .await
            });
            app.snapshots.changed().await.unwrap();
            let client = app.client.clone();
            let queued = tokio::spawn(async move { client.return_home().await });
            tokio::task::yield_now().await;
            assert!(!current.is_finished());
            assert!(!queued.is_finished());
            assert!(matches!(
                app.snapshots.borrow().command_status,
                CommandStatus::Executing {
                    operation: ForegroundOperation::EnteringProductionMode,
                    ..
                }
            ));
            current.abort();
            queued.abort();
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
