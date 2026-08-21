        use super::*;

        pub(super) async fn enter(
            app: &AppControllerClient,
            path: &std::path::Path,
        ) -> ModeSessionId {
            match app.enter_production_mode(path.into()).await {
                EnterProductionModeResponse::EnteredProductionMode(session) => session,
                response => panic!("unexpected response: {response:?}"),
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn invalid_mode_and_no_frame_never_contact_actor() {
            let (mut app, camera, barrier, _writer, inspection, _projection, _events) =
                recording_controller();
            app.wait_until_running().await;
            assert!(matches!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::InvalidMode(_)
            ));
            assert!(inspection.requests.lock().unwrap().is_empty());

            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            enter(&app.client, file.path()).await;
            assert_eq!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::NoFrame
            );
            assert!(inspection.requests.lock().unwrap().is_empty());
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn new_frame_and_config_change_do_not_change_the_accepted_request() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, writer, inspection, _projection, events) =
                recording_controller();
            app.wait_until_running().await;
            let session = enter(&app.client, file.path()).await;
            let old_frame = frame(1);
            writer.publish(old_frame.clone());
            let accepted = metadata(session, &old_frame);
            inspection.respond_with(SubmitInspectionResponse::Accepted(accepted.clone()));
            assert_eq!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::InspectionAccepted(accepted.clone())
            );
            let fixed_plan = {
                let requests = inspection.requests.lock().unwrap();
                assert_eq!(requests.len(), 1);
                assert!(Arc::ptr_eq(&requests[0].frame, &old_frame));
                Arc::clone(&requests[0].plan)
            };
            writer.publish(frame(2));
            std::fs::write(file.path(), b"changed after load").unwrap();
            app.snapshots.borrow_and_update();

            let shown = completed(accepted.clone(), old_frame.clone());
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: shown,
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            let busy = metadata(ModeSessionIdGenerator::new().next(), &old_frame);
            inspection.respond_with(SubmitInspectionResponse::Busy(busy.clone()));
            assert_eq!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::Busy(busy)
            );
            {
                let requests = inspection.requests.lock().unwrap();
                assert_eq!(requests.len(), 2);
                assert!(Arc::ptr_eq(&requests[0].plan, &fixed_plan));
                assert!(Arc::ptr_eq(&requests[0].frame, &old_frame));
            }
            assert!(
                matches!(&app.snapshots.borrow().screen, crate::app_controller::snapshot::Screen::Production(screen) if screen.presentation.is_some())
            );
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
