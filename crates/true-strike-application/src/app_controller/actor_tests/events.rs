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
            presentation: completed_with_identity(
                current.clone(),
                owned.clone(),
                "current",
                "Current identity",
            ),
        })
        .unwrap();
    app.snapshots
        .wait_for(|snapshot| {
            matches!(
                &snapshot.screen,
                crate::app_controller::snapshot::Screen::Production(screen)
                    if screen.presentation.as_ref().is_some_and(|presentation| {
                        presentation.stage_identities()[0].display_name() == "Current identity"
                            && Arc::ptr_eq(presentation.frame_set().get(&main_channel()).unwrap(), &owned)
                    })
            )
        })
        .await
        .unwrap();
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
        .send(InspectionEvent::InspectionCompleted {
            presentation: completed_with_identity(
                foreign,
                foreign_frame,
                "foreign",
                "Foreign identity",
            ),
        })
        .unwrap();
    events
        .send(InspectionEvent::InspectionFailed {
            presentation: failed(current.clone(), owned.clone()),
        })
        .unwrap();
    app.snapshots
        .wait_for(|snapshot| {
            matches!(
                &snapshot.screen,
                crate::app_controller::snapshot::Screen::Production(screen)
                    if matches!(
                        screen.presentation.as_ref().map(|value| value.outcome()),
                        Some(InspectionPresentationOutcome::Failed(_))
                    )
            )
        })
        .await
        .unwrap();
    assert!(weak_foreign.upgrade().is_none());
    assert_eq!(
        return_home_after_camera_stop_boundary(&mut app, &barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    barrier.reset();
    let home_frame = frame(5);
    let weak_home = Arc::downgrade(&home_frame);
    events
        .send(InspectionEvent::InspectionCompleted {
            presentation: completed_with_identity(
                current,
                home_frame,
                "stale",
                "Stale home identity",
            ),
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
            presentation: completed_with_identity(
                second_metadata,
                second_frame.clone(),
                "second",
                "Second identity",
            ),
        })
        .unwrap();
    app.snapshots
        .wait_for(|snapshot| {
            matches!(
                &snapshot.screen,
                crate::app_controller::snapshot::Screen::Production(screen)
                    if screen.presentation.as_ref().is_some_and(|presentation| {
                        presentation.stage_identities()[0].display_name() == "Second identity"
                            && Arc::ptr_eq(presentation.frame_set().get(&main_channel()).unwrap(), &second_frame)
                    })
            )
        })
        .await
        .unwrap();
    assert!(weak_home.upgrade().is_none());
    let late = frame(7);
    let released = Arc::downgrade(&late);
    events
        .send(InspectionEvent::InspectionFailed {
            presentation: failed(metadata(session, &late), late),
        })
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while released.upgrade().is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("previous session result retained");
    assert!(matches!(&app.snapshots.borrow().screen,
        crate::app_controller::snapshot::Screen::Production(screen) if screen.presentation.as_ref().unwrap().metadata().mode_session_id() == second));
    assert_eq!(
        return_home_after_camera_stop_boundary(&mut app, &barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    app.completion.abort();
    camera.completion.abort();
}
