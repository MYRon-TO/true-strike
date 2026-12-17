#[path = "support/marked.rs"]
mod marked;
use marked::{GREEN, PRODUCT, binding, factory, image, return_home, wait_blocked};
use true_strike_application::{
    app_controller::{
        message::{
            EnterEditModeResponse, InspectionScope, ModifyDraftResponse, OpenEditChannelsResponse,
            SaveDraftResponse, StartTestInspectionResponse, ValidateDraftResponse,
        },
        snapshot::Screen,
    },
    camera::fake::{FakeBarrier, FakeCaptureStep},
    domain::id::{DecisionFieldId, StageId},
    inspection::{presentation::InspectionPresentationOutcome, result::ScopeResult},
    scheme::{DecisionRule, DraftMutation, Expression, decode},
};
use true_strike_bin::test_support::start_application_with_camera_factory;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_reference_draft_is_staged_but_rejected_by_validation_save_and_test() {
    let factory = factory();
    let stop = FakeBarrier::new();
    let events = factory.push_controlled_script(
        "a",
        [
            image(GREEN),
            FakeCaptureStep::Block(stop.clone()),
            image(GREEN),
        ],
        None,
        None,
    );
    let mut application = start_application_with_camera_factory(factory.clone()).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_owned();
    std::fs::write(&path, PRODUCT).unwrap();
    assert!(matches!(
        application.client.enter_edit_mode(path.clone()).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    assert_eq!(factory.counters(), (0, 0, 0));
    let choice = binding("left", "a");
    let left = choice.channel_id.clone();
    assert_eq!(
        application.client.open_edit_channels(vec![choice]).await,
        OpenEditChannelsResponse::ChannelsOpened(vec![left.clone()])
    );
    wait_blocked(&events);
    assert_eq!(
        application
            .client
            .modify_draft(
                0,
                DraftMutation::SetDecisionRule(DecisionRule::Expression(
                    Expression::StageOutputRef {
                        stage_id: StageId::new("missing_stage").unwrap(),
                        field_id: DecisionFieldId::new("matched").unwrap(),
                    },
                )),
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert!(matches!(
        application.client.validate_draft().await,
        ValidateDraftResponse::ConfigInvalid { ref code, .. }
            if code == "decision_rule.reference_stage_not_found"
    ));
    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::ConfigInvalid { ref code, .. }
            if code == "decision_rule.reference_stage_not_found"
    ));
    assert!(matches!(
        application.client.start_test_inspection(InspectionScope::Workpiece).await,
        StartTestInspectionResponse::ConfigInvalid { ref code, .. }
            if code == "decision_rule.reference_stage_not_found"
    ));
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Edit(ref edit) if edit.draft.draft_version == 1
    ));

    assert_eq!(std::fs::read(&path).unwrap(), PRODUCT);
    let scope = InspectionScope::Channel(left.clone());
    let StartTestInspectionResponse::InspectionAccepted(metadata) = application
        .client
        .start_test_inspection(scope.clone())
        .await
    else {
        panic!("left test rejected")
    };
    assert_eq!(metadata.scope(), &scope);
    assert_eq!(
        metadata.frame_ids(),
        &[(
            left.clone(),
            application.latest_frame.latest(&left).unwrap().frame_id()
        )]
        .into()
    );
    {
        let ready = application
            .snapshots
            .wait_for(|s| matches!(&s.screen, Screen::Edit(e) if e.presentation.is_some()))
            .await
            .unwrap();
        let Screen::Edit(edit) = &ready.screen else {
            unreachable!()
        };
        let presentation = edit.presentation.as_ref().unwrap();
        assert_eq!(presentation.metadata(), &metadata);
        let InspectionPresentationOutcome::Completed(output) = presentation.outcome() else {
            panic!("left test failed")
        };
        assert_eq!(output.scope_result, ScopeResult::ChannelTest);
        assert_eq!(output.channels.len(), 1);
        assert_eq!(output.channels[0].channel_id, left);
        assert_eq!(
            output.channels[0].stage_outputs[0].stage_id.as_str(),
            "left_mark"
        );
    }
    let original = decode(PRODUCT).unwrap();
    assert_eq!(
        application
            .client
            .modify_draft(
                1,
                DraftMutation::SetDecisionRule(original.decision_rule.clone())
            )
            .await,
        ModifyDraftResponse::DraftModified(2)
    );
    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::DraftSaved { revision: 2, .. }
    ));
    return_home(&mut application, stop, 1).await;
    assert!(matches!(
        application.client.enter_edit_mode(path).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("expected reloaded edit")
        };
        assert_eq!(edit.draft.revision, 2);
        assert_eq!(edit.draft.channels, original.channels);
        assert_eq!(edit.draft.decision_rule, original.decision_rule);
    }
    assert_eq!(
        application.client.validate_draft().await,
        ValidateDraftResponse::DraftValid
    );
    application.client.shutdown().await;
}
