#[path = "support/channel.rs"]
mod channel;
#[allow(dead_code)]
mod support;

use std::sync::{Arc, Condvar, Mutex};

use true_strike_application as true_strike;

use true_strike::{
    app_controller::{
        message::{
            EnterEditModeResponse, InspectionScope, ModifyDraftResponse, ReturnHomeResponse,
            SaveDraftResponse, StartTestInspectionResponse, ValidateDraftResponse,
        },
        snapshot::Screen,
    },
    camera::adapter::{
        CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraOpenError, CapturedImage,
    },
    domain::id::{DecisionFieldId, OperatorId, StageId},
    domain::time::UtcClock,
    inspection::{
        message::InspectionKind,
        presentation::InspectionPresentationOutcome,
        result::{InspectionDecision, ScopeResult},
    },
    scheme::{
        ConfigLocation, DecisionRule, DraftMutation, Expression, OperatorRegistry, StageLocation,
        decode, validate_config,
    },
};
use true_strike_bin::test_support::start_application_with_camera_factory;

#[derive(Clone)]
struct FrameGate {
    release: Arc<(Mutex<bool>, Condvar)>,
    capture_entries: tokio::sync::watch::Sender<u64>,
}

impl Default for FrameGate {
    fn default() -> Self {
        Self {
            release: Arc::new((Mutex::new(false), Condvar::new())),
            capture_entries: tokio::sync::watch::channel(0).0,
        }
    }
}

impl FrameGate {
    fn publish(&self) {
        let (ready, changed) = &*self.release;
        *ready.lock().unwrap() = true;
        changed.notify_all();
    }

    fn capture_entries(&self) -> tokio::sync::watch::Receiver<u64> {
        self.capture_entries.subscribe()
    }
}
struct FakeFactory(FrameGate);
impl CameraDeviceFactory for FakeFactory {
    fn enumerate(&self) -> support::Enumeration {
        support::cameras()
    }
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        Ok(Box::new(FakeCamera(self.0.clone())))
    }
}
struct FakeCamera(FrameGate);
impl CameraDevice for FakeCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        let (ready, changed) = &*self.0.release;
        let mut ready = ready.lock().unwrap();
        while !*ready {
            ready = changed.wait(ready).unwrap();
        }
        drop(ready);
        self.0.capture_entries.send_modify(|entries| {
            *entries = entries
                .checked_add(1)
                .expect("capture entry count exhausted");
        });
        Ok(CapturedImage {
            captured_at: clock.now().map_err(CameraAdapterError::ClockFailed)?,
            width: 1280,
            height: 720,
            pixels: support::rgb_by_coordinate(1280, 720, |x, y| {
                if (400..800).contains(&x) && (200..500).contains(&y) {
                    [255, 255, 255]
                } else {
                    [0, 0, 0]
                }
            })
            .pixels,
        })
    }
    fn close(&mut self) -> Result<(), CameraAdapterError> {
        Ok(())
    }
}

async fn wait_for_test_result(
    application: &mut true_strike::application::runtime::ApplicationPort,
) {
    loop {
        let ready = matches!(&application.snapshots.borrow().screen,
            Screen::Edit(edit) if edit.presentation.as_ref().is_some_and(|p|
                p.metadata().inspection_kind() == InspectionKind::Test
                && matches!(p.outcome(), InspectionPresentationOutcome::Completed(output) if output.scope_result == ScopeResult::Workpiece(InspectionDecision::Fail))));
        if ready {
            return;
        }
        application.snapshots.changed().await.unwrap();
    }
}

#[tokio::test]
async fn formal_graph_completes_edit_validate_test_save_and_return_home() {
    let gate = FrameGate::default();
    let mut application =
        start_application_with_camera_factory(Arc::new(FakeFactory(gate.clone()))).await;
    let directory = support::temp_directory();
    let path = directory.path().join("edit.json");
    support::write_utf8(
        &path,
        r#"{
  "format_version": 3,
  "scheme_id": "edit_scheme",
  "revision": 1,
  "name": "Original",
  "channels":[{"channel_id":"main","display_name":"Main","stages": [
    {"stage_id":"stage_a","display_name":"Original stage","operator_id":"color_mean_match","enabled":false,"parameters":{"roi":{"x":0.1,"y":0.1,"width":0.8,"height":0.8},"target":{"h_deg":120.0,"s":0.5,"v":0.5},"tolerance":{"h_deg":10.0,"s":0.1,"v":0.1}}},
    {"stage_id":"stage_b","display_name":"Second stage","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.2,"y":0.2,"width":0.6,"height":0.6},"target":{"h_deg":60.0,"s":0.4,"v":0.4},"tolerance":{"h_deg":5.0,"s":0.1,"v":0.1}}}
  ]}],
  "decision_rule": {"kind": "always_pass"}
}"#,
    )
    .unwrap();

    let session = match application.client.enter_edit_mode(path.clone()).await {
        EnterEditModeResponse::EnteredEditMode(session) => session,
        response => panic!("unexpected edit entry: {response:?}"),
    };
    let replacement_parameters = {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(initial) = &snapshot.screen else {
            panic!("Edit expected")
        };
        assert_eq!(initial.mode_session_id, session);
        assert_eq!(initial.draft.draft_version, 0);
        initial.draft.channels[0].stages[0].parameters.clone()
    };

    channel::open_main(&application).await;
    assert_eq!(
        application
            .client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::NoFrame(channel::main_channel())
    );
    assert_eq!(
        application
            .client
            .modify_draft(9, DraftMutation::SetName("stale".into()))
            .await,
        ModifyDraftResponse::DraftVersionConflict {
            expected: 9,
            actual: 0,
        }
    );
    assert_eq!(
        application
            .client
            .modify_draft(0, DraftMutation::SetName("Unsaved".into()))
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert_eq!(
        application
            .client
            .modify_draft(
                1,
                DraftMutation::SetStageDisplayName {
                    stage_id: StageId::new("stage_a").unwrap(),
                    display_name: "Renamed stage".into(),
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(2)
    );
    assert_eq!(
        application
            .client
            .modify_draft(2, DraftMutation::SetDecisionRule(DecisionRule::AlwaysFail))
            .await,
        ModifyDraftResponse::DraftModified(3)
    );
    assert_eq!(
        application
            .client
            .modify_draft(
                3,
                DraftMutation::SetStageEnabled {
                    stage_id: StageId::new("stage_b").unwrap(),
                    enabled: false,
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(4)
    );
    assert_eq!(
        application
            .client
            .modify_draft(
                4,
                DraftMutation::MoveStage {
                    stage_id: StageId::new("stage_b").unwrap(),
                    before_stage_id: Some(StageId::new("stage_a").unwrap()),
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(5)
    );
    assert_eq!(
        application
            .client
            .modify_draft(
                5,
                DraftMutation::ReplaceStageDefinition {
                    stage_id: StageId::new("stage_a").unwrap(),
                    operator_id: OperatorId::new("color_mean_match").unwrap(),
                    parameters: replacement_parameters,
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(6)
    );
    assert_eq!(
        application.client.validate_draft().await,
        ValidateDraftResponse::DraftValid
    );

    gate.publish();
    while application
        .latest_frame
        .latest(&channel::main_channel())
        .is_none()
    {
        tokio::task::yield_now().await;
    }
    assert!(
        matches!(application.client.start_test_inspection(InspectionScope::Workpiece).await, StartTestInspectionResponse::InspectionAccepted(metadata) if metadata.inspection_kind() == InspectionKind::Test)
    );
    wait_for_test_result(&mut application).await;

    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::DraftSaved {
            revision: 2,
            draft_version: 7,
            ..
        }
    ));
    let bytes = std::fs::read(&path).unwrap();
    let config = decode(&bytes).unwrap();
    validate_config(
        &config,
        &OperatorRegistry::formal(true_strike::config::INSPECTION_CANCELLATION_GRACE_PERIOD),
    )
    .unwrap();
    assert_eq!(config.revision, 2);
    assert_eq!(config.name, "Unsaved");
    assert_eq!(
        config.channels[0]
            .stages
            .iter()
            .map(|stage| (stage.stage_id.as_str(), stage.display_name.as_str()))
            .collect::<Vec<_>>(),
        [("stage_b", "Second stage"), ("stage_a", "Renamed stage")]
    );
    assert!(config.channels[0].stages.iter().all(|stage| !stage.enabled));
    assert_eq!(
        config.channels[0].stages[1].operator_id.as_str(),
        "color_mean_match"
    );
    assert_eq!(config.decision_rule, DecisionRule::AlwaysFail);

    for (draft_version, stage_id) in [(7, "stage_b"), (8, "stage_a")] {
        assert_eq!(
            application
                .client
                .modify_draft(
                    draft_version,
                    DraftMutation::RemoveStage(StageId::new(stage_id).unwrap()),
                )
                .await,
            ModifyDraftResponse::DraftModified(draft_version + 1)
        );
    }
    assert_eq!(
        application.client.validate_draft().await,
        ValidateDraftResponse::DraftValid
    );
    assert!(matches!(
        application
            .client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(_)
    ));
    wait_for_test_result(&mut application).await;

    // Returning home cancels the unsaved empty draft. Reloading must recover the saved revision,
    // stage order, and display names rather than the discarded edits.
    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Home
    ));
    assert!(matches!(
        application.client.enter_edit_mode(path).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(reloaded) = &snapshot.screen else {
            panic!("Edit expected after reload")
        };
        assert_eq!(reloaded.draft.revision, 2);
        assert_eq!(
            reloaded.draft.channels[0]
                .stages
                .iter()
                .map(|stage| (stage.stage_id.as_str(), stage.display_name.as_str()))
                .collect::<Vec<_>>(),
            [("stage_b", "Second stage"), ("stage_a", "Renamed stage")]
        );
    }

    assert_eq!(
        application
            .client
            .modify_draft(
                0,
                DraftMutation::SetStageDisplayName {
                    stage_id: StageId::new("stage_b").unwrap(),
                    display_name: "Renamed stage".into(),
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    let invalid_name = application
        .client
        .modify_draft(
            1,
            DraftMutation::SetStageDisplayName {
                stage_id: StageId::new("stage_a").unwrap(),
                display_name: "".into(),
            },
        )
        .await;
    assert!(matches!(
        invalid_name,
        ModifyDraftResponse::ConfigInvalid {
            location: ConfigLocation::Stage {channel_index:0,
                index: 1,
                location: StageLocation::DisplayName,
            },
            ref code,
            ..
        } if code == "stage.display_name.empty"
    ));
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("Edit expected after failed name mutation");
        };
        assert_eq!(edit.draft.draft_version, 1);
        assert_eq!(
            edit.draft.channels[0]
                .stages
                .iter()
                .map(|stage| (stage.stage_id.as_str(), stage.display_name.as_str()))
                .collect::<Vec<_>>(),
            [("stage_b", "Renamed stage"), ("stage_a", "Renamed stage")]
        );
    }

    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Home
    ));
    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}

#[tokio::test]
async fn typed_reference_and_stage_identity_survive_name_save_reload_cycle() {
    let gate = FrameGate::default();
    let application =
        start_application_with_camera_factory(Arc::new(FakeFactory(gate.clone()))).await;
    let directory = support::temp_directory();
    let path = directory.path().join("typed-reference.json");
    support::write_utf8(
        &path,
        r#"{
  "format_version": 3,
  "scheme_id": "typed_reference",
  "revision": 1,
  "name": "Typed reference",
  "channels":[{"channel_id":"main","display_name":"Main","stages": [
    {"stage_id":"stage_a","display_name":"First","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.1,"y":0.1,"width":0.8,"height":0.8},"target":{"h_deg":120.0,"s":0.5,"v":0.5},"tolerance":{"h_deg":10.0,"s":0.1,"v":0.1}}},
    {"stage_id":"stage_b","display_name":"Second","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.2,"y":0.2,"width":0.6,"height":0.6},"target":{"h_deg":60.0,"s":0.4,"v":0.4},"tolerance":{"h_deg":5.0,"s":0.1,"v":0.1}}}
  ]}],
  "decision_rule": {"kind":"expression","expression":{"kind":"stage_output_ref","stage_id":"stage_b","field_id":"matched"}}
}"#,
    )
    .unwrap();

    let session = match application.client.enter_edit_mode(path.clone()).await {
        EnterEditModeResponse::EnteredEditMode(session) => session,
        response => panic!("unexpected edit entry: {response:?}"),
    };
    let (original_parameters, original_rule) = {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("Edit expected");
        };
        assert_eq!(edit.mode_session_id, session);
        (
            edit.draft.channels[0].stages[0].parameters.clone(),
            edit.draft.decision_rule.clone(),
        )
    };

    assert_eq!(
        application
            .client
            .modify_draft(
                0,
                DraftMutation::SetStageDisplayName {
                    stage_id: StageId::new("stage_a").unwrap(),
                    display_name: "Renamed first".into(),
                },
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("Edit expected after rename");
        };
        assert_eq!(
            edit.draft.channels[0].stages[0].stage_id,
            StageId::new("stage_a").unwrap()
        );
        assert_eq!(
            edit.draft.channels[0].stages[0].parameters,
            original_parameters
        );
        assert_eq!(edit.draft.decision_rule, original_rule);
    }
    assert_eq!(
        application.client.validate_draft().await,
        ValidateDraftResponse::DraftValid
    );
    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::DraftSaved {
            revision: 2,
            draft_version: 2,
            ..
        }
    ));

    let saved = decode(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved.channels[0].stages[0].stage_id,
        StageId::new("stage_a").unwrap()
    );
    assert_eq!(saved.channels[0].stages[0].display_name, "Renamed first");
    assert_eq!(saved.channels[0].stages[0].parameters, original_parameters);
    assert!(matches!(
        saved.decision_rule,
        DecisionRule::Expression(Expression::StageOutputRef { stage_id, field_id })
            if stage_id == StageId::new("stage_b").unwrap()
                && field_id == DecisionFieldId::new("matched").unwrap()
    ));

    gate.publish();
    assert_eq!(
        application.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        application.client.enter_edit_mode(path).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!("Edit expected after reload");
        };
        assert_eq!(edit.draft.revision, 2);
        assert_eq!(
            edit.draft.channels[0].stages[0].stage_id,
            StageId::new("stage_a").unwrap()
        );
        assert_eq!(
            edit.draft.channels[0].stages[0].display_name,
            "Renamed first"
        );
        assert_eq!(edit.draft.decision_rule, original_rule);
    }
    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}

#[path = "edit_workflow/shape_save.rs"]
mod shape_save;

#[path = "edit_workflow/real_shape_loop.rs"]
mod real_shape_loop;
