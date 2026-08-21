        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn valid_scheme_is_atomically_committed_before_response() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;

            let response = app
                .client
                .enter_production_mode(file.path().to_path_buf())
                .await;
            let mode_session_id = match response {
                EnterProductionModeResponse::EnteredProductionMode(id) => id,
                response => panic!("expected successful entry, got {response:?}"),
            };
            assert_eq!(app.snapshots.borrow().command_status, CommandStatus::Idle);
            assert!(matches!(
                &app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Production(screen)
                    if screen.mode_session_id == mode_session_id && screen.config_path == file.path()
            ));

            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn load_failure_keeps_home_and_invalid_mode_does_not_reload() {
            let missing = tempfile::tempdir().unwrap().path().join("missing.json");
            let (mut app, camera, barrier, _projection, _events) = controller();
            app.wait_until_running().await;
            assert!(matches!(
                app.client.enter_production_mode(missing).await,
                EnterProductionModeResponse::ConfigLoadFailed {
                    phase: crate::scheme::ConfigLoadPhase::Open,
                    ..
                }
            ));
            assert!(matches!(
                app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Home
            ));

            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            app.client
                .enter_production_mode(file.path().to_path_buf())
                .await;
            std::fs::remove_file(file.path()).unwrap();
            assert!(matches!(
                app.client
                    .enter_production_mode(file.path().to_path_buf())
                    .await,
                EnterProductionModeResponse::InvalidMode(_)
            ));

            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
