use super::*;

pub(super) async fn enter(app: &AppControllerClient, path: &std::path::Path) -> ModeSessionId {
    match app.enter_edit_mode(path.into()).await {
        EnterEditModeResponse::EnteredEditMode(session) => session,
        response => panic!("unexpected response: {response:?}"),
    }
}

pub(super) async fn enter_with_camera(
    app: &AppControllerClient,
    path: &std::path::Path,
) -> ModeSessionId {
    let session = enter(app, path).await;
    assert_eq!(
        app.pair_edit(session, 0, main_bindings(), &[]).await,
        ApplyEditBindingsResponse::EditBindingsApplied(main_bindings())
    );
    session
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn edit_entry_and_modify_use_complete_versioned_snapshots() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    let (mut app, camera, barrier, _projection, _events) = controller();
    app.wait_until_running().await;
    let session = enter(&app.client, file.path()).await;
    assert!(matches!(&app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.mode_session_id == session && edit.draft.draft_version == 0 && edit.draft.channels[0].stages.is_empty()));
    assert_eq!(
        app.client
            .modify_draft(9, DraftMutation::SetName("ignored".into()))
            .await,
        ModifyDraftResponse::DraftVersionConflict {
            expected: 9,
            actual: 0
        }
    );
    assert_eq!(
        app.client
            .modify_draft(0, DraftMutation::SetName("Edited".into()))
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert!(matches!(&app.snapshots.borrow().screen,
                crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.draft.draft_version == 1 && edit.draft.name == "Edited"));
    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stage_display_name_modify_is_atomic_and_versioned_for_both_observation_orders() {
    const WITH_STAGE: &[u8] = br#"{
        "format_version": 3,
        "scheme_id": "rename",
        "revision": 1,
        "name": "Rename",
        "channels":[{"channel_id":"main","display_name":"Main","stages": [{"stage_id":"a","display_name":"Original","operator_id":"color_mean_match","enabled":false,"parameters":{"roi":{"x":0.1,"y":0.1,"width":0.8,"height":0.8},"target":{"h_deg":120.0,"s":0.5,"v":0.5},"tolerance":{"h_deg":10.0,"s":0.1,"v":0.1}}}]}],
        "decision_rule": {"kind":"always_pass"}
    }"#;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), WITH_STAGE).unwrap();
    let (mut app, camera, barrier, _projection, _events) = controller();
    app.wait_until_running().await;
    enter(&app.client, file.path()).await;

    assert_eq!(
        app.client
            .modify_draft(
                0,
                DraftMutation::SetStageDisplayName {
                    stage_id: crate::domain::id::StageId::new("a").unwrap(),
                    display_name: "First".into(),
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert!(matches!(&app.snapshots.borrow().screen,
        crate::app_controller::snapshot::Screen::Edit(edit)
            if edit.draft.draft_version == 1 && edit.draft.channels[0].stages[0].display_name == "First"));

    app.snapshots.borrow_and_update();
    let client = app.client.clone();
    let response = tokio::spawn(async move {
        client
            .modify_draft(
                1,
                DraftMutation::SetStageDisplayName {
                    stage_id: crate::domain::id::StageId::new("a").unwrap(),
                    display_name: "Second".into(),
                },
            )
            .await
    });
    loop {
        app.snapshots.changed().await.unwrap();
        let renamed = matches!(&app.snapshots.borrow_and_update().screen,
            crate::app_controller::snapshot::Screen::Edit(edit)
                if edit.draft.draft_version == 2 && edit.draft.channels[0].stages[0].display_name == "Second");
        if renamed {
            break;
        }
    }
    assert_eq!(
        response.await.unwrap(),
        ModifyDraftResponse::DraftModified(2)
    );

    assert!(matches!(
        app.client
            .modify_draft(
                1,
                DraftMutation::SetStageDisplayName {
                    stage_id: crate::domain::id::StageId::new("a").unwrap(),
                    display_name: String::new(),
                },
            )
            .await,
        ModifyDraftResponse::DraftVersionConflict {
            expected: 1,
            actual: 2
        }
    ));
    assert!(matches!(&app.snapshots.borrow().screen,
        crate::app_controller::snapshot::Screen::Edit(edit)
            if edit.draft.draft_version == 2 && edit.draft.channels[0].stages[0].display_name == "Second"));

    let response = app
        .client
        .modify_draft(
            2,
            DraftMutation::SetStageDisplayName {
                stage_id: crate::domain::id::StageId::new("a").unwrap(),
                display_name: String::new(),
            },
        )
        .await;
    assert!(
        matches!(response, ModifyDraftResponse::ConfigInvalid { ref code, .. } if code == "stage.display_name.empty")
    );
    assert!(matches!(&app.snapshots.borrow().screen,
        crate::app_controller::snapshot::Screen::Edit(edit)
            if edit.draft.draft_version == 2 && edit.draft.channels[0].stages[0].display_name == "Second"));

    barrier.release();
    app.completion.abort();
    camera.completion.abort();
}
