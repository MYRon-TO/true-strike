use super::*;

pub(super) async fn enter(app: &AppControllerClient, path: &std::path::Path) -> ModeSessionId {
    match app
        .enter_production_mode(path.into(), main_bindings())
        .await
    {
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
        StartProductionInspectionResponse::NoFrame(main_channel())
    );
    assert!(inspection.requests.lock().unwrap().is_empty());
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_frame_and_config_change_do_not_change_the_accepted_request() {
    const NAMED_STAGE: &[u8] = br#"{
        "format_version":3,"scheme_id":"production_identity","revision":1,"name":"Production identity",
        "channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"pinned","display_name":"Production accepted name","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.0,"y":0.0,"width":1.0,"height":1.0},"target":{"h_deg":0.0,"s":0.0,"v":0.0},"tolerance":{"h_deg":0.0,"s":0.0,"v":0.0}}}]}],
        "decision_rule":{"kind":"always_pass"}}
    "#;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("production.json");
    std::fs::write(&path, NAMED_STAGE).unwrap();
    let (mut app, camera, barrier, writer, inspection, _projection, events) =
        recording_controller();
    app.wait_until_running().await;
    let session = enter(&app.client, &path).await;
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
        assert!(Arc::ptr_eq(
            requests[0].frame_set.get(&main_channel()).unwrap(),
            &old_frame
        ));
        let InspectionTaskPlan::Workpiece(plan) = &requests[0].plan else {
            panic!("expected production plan")
        };
        Arc::clone(plan)
    };
    writer.publish(frame(2));
    std::fs::write(&path, b"changed after acceptance").unwrap();
    std::fs::remove_file(&path).unwrap();
    app.snapshots.borrow_and_update();

    let stage = &fixed_plan.channels()[0].executable_stages()[0];
    let shown = completed_with_identity(
        accepted.clone(),
        old_frame.clone(),
        stage.stage_id().as_str(),
        stage.display_name(),
    );
    events
        .send(InspectionEvent::InspectionCompleted {
            presentation: shown,
        })
        .unwrap();
    app.snapshots.changed().await.unwrap();
    assert!(matches!(&app.snapshots.borrow().screen,
        crate::app_controller::snapshot::Screen::Production(screen)
            if screen.presentation.as_ref().unwrap().stage_identities()[0].display_name()
                == "Production accepted name"));
    let busy = metadata(ModeSessionIdGenerator::new().next(), &old_frame);
    inspection.respond_with(SubmitInspectionResponse::Busy(busy.clone()));
    assert_eq!(
        app.client.start_production_inspection().await,
        StartProductionInspectionResponse::Busy(busy)
    );
    {
        let requests = inspection.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(
            matches!(&requests[1].plan, InspectionTaskPlan::Workpiece(plan) if Arc::ptr_eq(plan, &fixed_plan))
        );
        assert!(Arc::ptr_eq(
            requests[0].frame_set.get(&main_channel()).unwrap(),
            &old_frame
        ));
    }
    assert!(
        matches!(&app.snapshots.borrow().screen, crate::app_controller::snapshot::Screen::Production(screen) if screen.presentation.is_some())
    );
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}
