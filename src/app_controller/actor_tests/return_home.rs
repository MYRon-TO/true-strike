        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels() {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), VALID_EMPTY).unwrap();
            let (mut app, camera, barrier, writer, inspection, projection, events) =
                recording_controller();
            app.wait_until_running().await;
            let old = inspection::enter(&app.client, file.path()).await;
            app.snapshots.borrow_and_update();
            let retained_frame = frame(8);
            let retained_weak = Arc::downgrade(&retained_frame);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(metadata(old, &retained_frame), retained_frame),
                })
                .unwrap();
            app.snapshots.changed().await.unwrap();
            let snapshot = app.snapshots.clone();
            let retained_snapshot = Arc::new(Mutex::new(Some(app.snapshots.borrow().clone())));
            let probe_retained_snapshot = retained_snapshot.clone();
            let probe_retained_weak = retained_weak.clone();
            *inspection.cancel_probe.lock().unwrap() = Some(Box::new(move || {
                assert!(matches!(
                    snapshot.borrow().screen,
                    crate::app_controller::snapshot::Screen::Home
                ));
                assert!(probe_retained_weak.upgrade().is_some());
                assert!(matches!(
                    probe_retained_snapshot
                        .lock()
                        .unwrap()
                        .as_ref()
                        .unwrap()
                        .screen,
                    crate::app_controller::snapshot::Screen::Production(_)
                ));
            }));
            assert_eq!(
                app.client.return_home().await,
                ReturnHomeResponse::ReturnedHome
            );
            retained_snapshot.lock().unwrap().take();
            assert!(retained_weak.upgrade().is_none());
            assert_eq!(&*inspection.cancellations.lock().unwrap(), &[old]);
            app.client.return_home().await;
            assert_eq!(inspection.cancellations.lock().unwrap().len(), 1);

            // A reliable old-session event arriving after Home must not recreate its result.
            let late_frame = frame(9);
            events
                .send(InspectionEvent::InspectionCompleted {
                    presentation: completed(metadata(old, &late_frame), late_frame),
                })
                .unwrap();

            let second = inspection::enter(&app.client, file.path()).await;
            assert!(matches!(
                &app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Production(screen)
                    if screen.presentation.is_none()
            ));
            app.snapshots.borrow_and_update();
            let old_metadata = metadata(old, &frame(7));
            projection
                .send(InspectionActorProjection::Cancelling(
                    old_metadata.clone(),
                    crate::inspection::message::CancellationReason::ReturnHome,
                ))
                .unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(
                matches!(&app.snapshots.borrow().inspection_status, crate::app_controller::snapshot::InspectionStatus::BusyWithPreviousSession { metadata, .. } if metadata.mode_session_id() == old && second != old)
            );
            let new_frame = frame(10);
            writer.publish(new_frame);
            inspection.respond_with(SubmitInspectionResponse::Busy(old_metadata.clone()));
            assert_eq!(
                app.client.start_production_inspection().await,
                StartProductionInspectionResponse::Busy(old_metadata)
            );
            app.snapshots.borrow_and_update();
            projection.send(InspectionActorProjection::Idle).unwrap();
            app.snapshots.changed().await.unwrap();
            assert!(matches!(
                app.snapshots.borrow().inspection_status,
                crate::app_controller::snapshot::InspectionStatus::Idle
            ));
            barrier.release();
            app.completion.abort();
            camera.completion.abort();
        }
