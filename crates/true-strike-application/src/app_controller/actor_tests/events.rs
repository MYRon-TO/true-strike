use super::*;
use crate::app_controller::snapshot::{AcceptedInspectionStatus, Screen};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn completed_failed_timeout_home_and_foreign_sessions_are_filtered() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let (mut app, camera, barrier, writer, actor, _projection, events) = recording_controller();
    app.wait_until_running().await;
    let session = inspection::enter(&app.client, file.path()).await;
    app.snapshots.borrow_and_update();
    let owned = frame(3);
    let ids = InspectionIdGenerator::new();
    let current = metadata_for(session, &owned, ids.next(), InspectionKind::Production);
    writer.publish(owned.clone());
    actor.respond_with(SubmitInspectionResponse::Accepted(current.clone()));
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::InspectionAccepted(current.clone())
    );
    assert!(
        matches!(&app.snapshots.borrow().screen, Screen::Production(screen) if screen.latest_accepted.as_ref().unwrap().status == AcceptedInspectionStatus::Accepted)
    );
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
                Screen::Production(screen)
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
    let timeout = metadata_for(session, &owned, ids.next(), InspectionKind::Production);
    actor.respond_with(SubmitInspectionResponse::Accepted(timeout.clone()));
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::InspectionAccepted(timeout.clone())
    );
    events
        .send(InspectionEvent::InspectionFailed {
            presentation: failed(current.clone(), owned.clone()),
        })
        .unwrap();
    events
        .send(InspectionEvent::InspectionTimedOut {
            metadata: timeout.clone(),
        })
        .unwrap();
    app.snapshots.wait_for(|snapshot| {
        matches!(&snapshot.screen, Screen::Production(screen)
            if screen.latest_accepted.as_ref().unwrap().status == AcceptedInspectionStatus::TimedOut)
    }).await.unwrap();
    actor.respond_with(SubmitInspectionResponse::Busy(current.clone()));
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::Busy(current.clone())
    );
    {
        let snapshot = app.snapshots.borrow();
        let Screen::Production(screen) = &snapshot.screen else {
            panic!()
        };
        assert_eq!(screen.latest_accepted.as_ref().unwrap().metadata, timeout);
        assert_eq!(screen.presentation.as_ref().unwrap().metadata(), &current);
        assert_eq!(
            screen
                .presentation_source
                .as_ref()
                .unwrap()
                .draft_content_id,
            None
        );
    }
    let failure = metadata_for(session, &owned, ids.next(), InspectionKind::Production);
    actor.respond_with(SubmitInspectionResponse::Accepted(failure.clone()));
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::InspectionAccepted(failure.clone())
    );
    let foreign_frame = frame(4);
    let weak_foreign = Arc::downgrade(&foreign_frame);
    let foreign_sessions = ModeSessionIdGenerator::new();
    let _ = foreign_sessions.next();
    let foreign = metadata_for(
        foreign_sessions.next(),
        &foreign_frame,
        failure.inspection_id(),
        InspectionKind::Production,
    );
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
            presentation: failed(failure.clone(), owned.clone()),
        })
        .unwrap();
    app.snapshots
        .wait_for(|snapshot| {
            matches!(
                &snapshot.screen,
                Screen::Production(screen)
                    if screen.latest_accepted.as_ref().unwrap().status == AcceptedInspectionStatus::Failed
                    && screen.presentation.as_ref().unwrap().metadata() == &failure
                    && matches!(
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
    writer.publish(second_frame.clone());
    actor.respond_with(SubmitInspectionResponse::Accepted(second_metadata.clone()));
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::InspectionAccepted(second_metadata.clone())
    );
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
                Screen::Production(screen)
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
        Screen::Production(screen) if screen.presentation.as_ref().unwrap().metadata().mode_session_id() == second));
    assert_eq!(
        return_home_after_camera_stop_boundary(&mut app, &barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn immediate_timeout_after_draft_change_preserves_the_previous_result_source() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let (mut app, camera, barrier, writer, actor, _projection, events) = recording_controller();
    app.wait_until_running().await;
    let session = enter_edit::enter_with_camera(&app.client, file.path()).await;
    let pinned = frame(3);
    writer.publish(pinned.clone());
    let ids = InspectionIdGenerator::new();
    let next = || metadata_for(session, &pinned, ids.next(), InspectionKind::Test);
    let first = next();
    actor.respond_with(SubmitInspectionResponse::Accepted(first.clone()));
    assert_eq!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(first.clone())
    );
    events
        .send(InspectionEvent::InspectionCompleted {
            presentation: completed(first.clone(), pinned.clone()),
        })
        .unwrap();
    app.snapshots
        .wait_for(|s| matches!(&s.screen, Screen::Edit(edit) if edit.presentation.is_some()))
        .await
        .unwrap();
    assert_eq!(
        app.client
            .modify_draft(
                0,
                DraftMutation::SetChannelDisplayName {
                    channel_id: main_channel(),
                    display_name: "Renamed".into()
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    let second = next();
    actor.respond_with(SubmitInspectionResponse::Accepted(second.clone()));
    let metadata = second.clone();
    *actor.submit_probe.lock().unwrap() = Some(Box::new(move || {
        events
            .send(InspectionEvent::InspectionTimedOut { metadata })
            .unwrap();
    }));
    assert_eq!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(second.clone())
    );
    let timed_out = app.snapshots.wait_for(|snapshot| {
        matches!(&snapshot.screen, Screen::Edit(edit)
            if edit.latest_accepted.as_ref().is_some_and(|a| a.status == AcceptedInspectionStatus::TimedOut))
    });
    let snapshot = tokio::time::timeout(std::time::Duration::from_secs(5), timed_out)
        .await
        .expect("lost terminal event queued before submit returned")
        .unwrap();
    let Screen::Edit(edit) = &snapshot.screen else {
        panic!()
    };
    let accepted = edit.latest_accepted.as_ref().unwrap();
    assert_eq!(accepted.metadata, second);
    assert_eq!(accepted.source.channels[0].display_name, "Renamed");
    assert_eq!(
        accepted.source.draft_content_id,
        Some(edit.draft.draft_content_id)
    );
    assert_eq!(edit.presentation.as_ref().unwrap().metadata(), &first);
    let previous = edit.presentation_source.as_ref().unwrap();
    assert_ne!(previous.draft_content_id, accepted.source.draft_content_id);
    assert_ne!(previous.channels[0].display_name, "Renamed");
    drop(snapshot);
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}
