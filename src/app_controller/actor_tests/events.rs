        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn completed_failed_timeout_home_and_foreign_sessions_are_filtered() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, _writer, _inspection, _projection, events) =
                recording_controller();
            app.wait_until_running().await;
            let session = inspection::enter(&app.client, file.path()).await;
            app.snapshots.borrow_and_update();
            let owned = frame(3);
            let current = metadata(session, &owned);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(current.clone(), owned.clone()),
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            app.snapshots.borrow_and_update();
            events
                .send(InspectionEvent::InspectionTimedOut {
                    metadata: current.clone(),
                })
                .unwrap();
            let foreign_frame = frame(4);
            let weak_foreign = Arc::downgrade(&foreign_frame);
            let foreign_sessions = ModeSessionIdGenerator::new();
            let _ = foreign_sessions.next();
            let foreign = metadata(foreign_sessions.next(), &foreign_frame);
            events
                .send(InspectionEvent::InspectionFailed {
                    presentation: failed(foreign, foreign_frame),
                })
                .unwrap();
            events
                .send(InspectionEvent::InspectionFailed {
                    presentation: failed(current.clone(), owned.clone()),
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(weak_foreign.upgrade().is_none());
            assert!(
                matches!(&app.snapshots.borrow().screen, crate::app_controller::snapshot::Screen::Production(screen) if matches!(screen.presentation.as_ref().unwrap().outcome(), InspectionPresentationOutcome::Failed(_)))
            );

            app.client.return_home().await;
            let home_frame = frame(5);
            let weak_home = Arc::downgrade(&home_frame);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(current, home_frame),
                })
                .unwrap();
            let second_file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(second_file.path(), VALID_EMPTY).unwrap();
            let second = inspection::enter(&app.client, second_file.path()).await;
            app.snapshots.borrow_and_update();
            let second_frame = frame(6);
            let second_metadata = metadata(second, &second_frame);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(second_metadata, second_frame),
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(weak_home.upgrade().is_none());
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
