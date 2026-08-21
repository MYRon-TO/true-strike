        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn test_request_uses_test_kind_and_actor_decides_busy() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, writer, inspection, _projection, _events) =
                recording_controller();
            app.wait_until_running().await;
            let session = enter_edit::enter(&app.client, file.path()).await;
            let current_frame = frame(12);
            writer.publish(current_frame.clone());
            let active = crate::inspection::message::InspectionMetadata::new(
                InspectionIdGenerator::new().next(),
                session,
                InspectionKind::Test,
                current_frame.frame_id(),
                SchemeId::new("empty_production").unwrap(),
                1,
                UtcTimestamp::new(2, 0).unwrap(),
            );
            inspection.respond_with(SubmitInspectionResponse::Busy(active.clone()));
            assert_eq!(
                app.client.start_test_inspection().await,
                StartTestInspectionResponse::Busy(active)
            );
            {
                let requests = inspection.requests.lock().unwrap();
                assert_eq!(requests.len(), 1);
                assert_eq!(requests[0].inspection_kind, InspectionKind::Test);
                assert_eq!(requests[0].mode_session_id, session);
            }
            assert_eq!(
                app.client.return_home().await,
                ReturnHomeResponse::ReturnedHome
            );
            assert_eq!(&*inspection.cancellations.lock().unwrap(), &[session]);
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
