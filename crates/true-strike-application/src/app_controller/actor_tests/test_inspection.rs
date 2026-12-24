use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_request_uses_test_kind_and_actor_decides_busy() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let (mut app, camera, barrier, writer, inspection, projection, _events) =
        recording_controller();
    app.wait_until_running().await;
    let session = enter_edit::enter_with_camera(&app.client, file.path()).await;
    let current_frame = frame(12);
    let active = crate::inspection::message::InspectionMetadata::new(
        InspectionIdGenerator::new().next(),
        session,
        InspectionKind::Test,
        InspectionScope::Workpiece,
        [(main_channel(), current_frame.frame_id())].into(),
        SchemeId::new("empty_production").unwrap(),
        1,
        UtcTimestamp::new(2, 0).unwrap(),
    );
    projection
        .send(InspectionActorProjection::Running(active.clone()))
        .unwrap();
    assert_eq!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::NoFrame(main_channel())
    );
    assert!(inspection.requests.lock().unwrap().is_empty());
    writer.publish(current_frame.clone());
    inspection.respond_with(SubmitInspectionResponse::Busy(active.clone()));
    assert_eq!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::Busy(active)
    );
    {
        let requests = inspection.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].inspection_kind, InspectionKind::Test);
        assert_eq!(requests[0].mode_session_id, session);
    }
    assert_eq!(
        return_home_after_camera_stop_boundary(&mut app, &barrier).await,
        ReturnHomeResponse::ReturnedHome
    );
    assert_eq!(&*inspection.cancellations.lock().unwrap(), &[session]);
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn accepted_test_plan_identity_survives_later_draft_display_name_edit() {
    const NAMED_STAGE: &[u8] = br#"{
        "format_version": 3,
        "scheme_id": "edit_identity",
        "revision": 1,
        "name": "Edit identity",
        "channels":[{"channel_id":"main","display_name":"Main","stages": [{"stage_id":"a","display_name":"Accepted name","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.0,"y":0.0,"width":1.0,"height":1.0},"target":{"h_deg":0.0,"s":0.0,"v":0.0},"tolerance":{"h_deg":0.0,"s":0.0,"v":0.0}}}]}],
        "decision_rule": {"kind":"always_pass"}
    }"#;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), NAMED_STAGE).unwrap();
    let (mut app, camera, barrier, writer, inspection, _projection, events) =
        recording_controller();
    app.wait_until_running().await;
    let session = enter_edit::enter_with_camera(&app.client, file.path()).await;
    let accepted_frame = frame(21);
    writer.publish(accepted_frame.clone());
    let accepted_metadata = crate::inspection::message::InspectionMetadata::new(
        InspectionIdGenerator::new().next(),
        session,
        InspectionKind::Test,
        InspectionScope::Workpiece,
        [(main_channel(), accepted_frame.frame_id())].into(),
        SchemeId::new("edit_identity").unwrap(),
        1,
        UtcTimestamp::new(2, 0).unwrap(),
    );
    inspection.respond_with(SubmitInspectionResponse::Accepted(
        accepted_metadata.clone(),
    ));
    assert!(matches!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(_)
    ));
    let accepted_plan = {
        let requests = inspection.requests.lock().unwrap();
        assert_eq!(
            requests[0].plan.channels()[0].executable_stages()[0].display_name(),
            "Accepted name"
        );
        requests[0].plan.clone()
    };
    assert_eq!(
        app.client
            .modify_draft(
                0,
                DraftMutation::SetStageDisplayName {
                    stage_id: crate::domain::id::StageId::new("a").unwrap(),
                    display_name: "Current draft name".into(),
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    let content = || {
        let snapshot = app.snapshots.borrow();
        let crate::app_controller::snapshot::Screen::Edit(edit) = &snapshot.screen else {
            panic!()
        };
        edit.draft.draft_content_id
    };
    let modified = content();
    assert_ne!(modified, Default::default());
    assert_eq!(
        app.client
            .modify_draft(
                1,
                DraftMutation::SetChannelDisplayName {
                    channel_id: main_channel(),
                    display_name: "Main".into()
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(2)
    );
    assert_eq!(content(), modified);
    assert_eq!(
        app.client
            .modify_draft(
                2,
                DraftMutation::SetChannelDisplayName {
                    channel_id: main_channel(),
                    display_name: "Renamed".into()
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(3)
    );
    let renamed = content();
    assert_ne!(renamed, modified);
    writer.publish(frame(22));
    assert!(matches!(
        app.client.save_draft().await,
        SaveDraftResponse::DraftSaved {
            revision: 2,
            draft_version: 4,
            ..
        }
    ));
    assert_eq!(content(), renamed);
    assert_eq!(accepted_plan.revision(), 1);
    assert!(Arc::ptr_eq(
        inspection.requests.lock().unwrap()[0]
            .frame_set
            .get(&main_channel())
            .unwrap(),
        &accepted_frame
    ));
    let accepted_stage = &accepted_plan.channels()[0].executable_stages()[0];
    events
        .send(InspectionEvent::InspectionCompleted {
            presentation: completed_with_identity(
                accepted_metadata,
                accepted_frame,
                accepted_stage.stage_id().as_str(),
                accepted_stage.display_name(),
            ),
        })
        .unwrap();
    loop {
        app.snapshots.changed().await.unwrap();
        let ready = matches!(&app.snapshots.borrow_and_update().screen,
            crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.draft.channels[0].stages[0].display_name == "Current draft name"
                && edit.presentation.as_ref().is_some_and(|presentation|
                    presentation.stage_identities()[0].display_name() == "Accepted name"));
        if ready {
            let snapshot = app.snapshots.borrow();
            let crate::app_controller::snapshot::Screen::Edit(edit) = &snapshot.screen else {
                panic!()
            };
            let source = edit.presentation_source.as_ref().unwrap();
            assert_eq!(source.channels[0].display_name, "Main");
            assert_eq!(source.draft_content_id, Some(Default::default()));
            break;
        }
    }
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}
