#[allow(dead_code)]
mod support;

use std::sync::{Arc, Condvar, Mutex};

use true_strike::{
    app_controller::{
        message::{
            EnterEditModeResponse, ModifyDraftResponse, ReturnHomeResponse, SaveDraftResponse,
            StartTestInspectionResponse, ValidateDraftResponse,
        },
        snapshot::Screen,
    },
    camera::adapter::{CameraAdapterError, CameraDevice, CameraDeviceFactory, CapturedImage},
    domain::time::UtcClock,
    inspection::{
        message::InspectionKind, presentation::InspectionPresentationOutcome,
        result::InspectionDecision,
    },
    lifecycle::start_application_with_camera_factory,
    scheme::{DecisionRule, DraftMutation, OperatorRegistry, decode, validate_config},
};

#[derive(Clone, Default)]
struct FrameGate(Arc<(Mutex<bool>, Condvar)>);
impl FrameGate {
    fn publish(&self) {
        let (ready, changed) = &*self.0;
        *ready.lock().unwrap() = true;
        changed.notify_all();
    }
}
struct FakeFactory(FrameGate);
impl CameraDeviceFactory for FakeFactory {
    fn start(&self) -> Result<Box<dyn CameraDevice>, CameraAdapterError> {
        Ok(Box::new(FakeCamera(self.0.clone())))
    }
}
struct FakeCamera(FrameGate);
impl CameraDevice for FakeCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        let (ready, changed) = &*self.0.0;
        let mut ready = ready.lock().unwrap();
        while !*ready {
            ready = changed.wait(ready).unwrap();
        }
        drop(ready);
        Ok(CapturedImage {
            captured_at: clock.now().map_err(CameraAdapterError::ClockFailed)?,
            width: 1,
            height: 1,
            pixels: vec![0, 255, 0],
        })
    }
    fn close(&mut self) -> Result<(), CameraAdapterError> {
        Ok(())
    }
}

async fn wait_for_test_result(application: &mut true_strike::lifecycle::StartedApplication) {
    loop {
        let ready = matches!(&application.snapshots.borrow().screen,
            Screen::Edit(edit) if edit.presentation.as_ref().is_some_and(|p|
                p.metadata().inspection_kind() == InspectionKind::Test
                && matches!(p.outcome(), InspectionPresentationOutcome::Completed(output) if output.decision == InspectionDecision::Fail)));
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
  "format_version": 2,
  "scheme_id": "edit_scheme",
  "revision": 1,
  "name": "Original",
  "stages": [{"stage_id":"stage_a","display_name":"Original stage","operator_id":"color_mean_match","enabled":false,"parameters":{"roi":{"x":0.1,"y":0.1,"width":0.8,"height":0.8},"target":{"h_deg":120.0,"s":0.5,"v":0.5},"tolerance":{"h_deg":10.0,"s":0.1,"v":0.1}}}],
  "decision_rule": {"kind": "always_pass"}
}"#,
    )
    .unwrap();

    let session = match application.client.enter_edit_mode(path.clone()).await {
        EnterEditModeResponse::EnteredEditMode(session) => session,
        response => panic!("unexpected edit entry: {response:?}"),
    };
    {
        let snapshot = application.snapshots.borrow();
        let Screen::Edit(initial) = &snapshot.screen else {
            panic!("Edit expected")
        };
        assert_eq!(initial.mode_session_id, session);
        assert_eq!(initial.draft.draft_version, 0);
    }

    assert_eq!(
        application.client.start_test_inspection().await,
        StartTestInspectionResponse::NoFrame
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
                    stage_id: true_strike::domain::id::StageId::new("stage_a").unwrap(),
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
        application.client.validate_draft().await,
        ValidateDraftResponse::DraftValid
    );

    gate.publish();
    while application.latest_frame.latest().is_none() {
        tokio::task::yield_now().await;
    }
    assert!(
        matches!(application.client.start_test_inspection().await, StartTestInspectionResponse::InspectionAccepted(metadata) if metadata.inspection_kind() == InspectionKind::Test)
    );
    wait_for_test_result(&mut application).await;

    assert!(matches!(
        application.client.save_draft().await,
        SaveDraftResponse::DraftSaved {
            revision: 2,
            draft_version: 4,
            ..
        }
    ));
    let bytes = std::fs::read(&path).unwrap();
    let config = decode(&bytes).unwrap();
    validate_config(&config, &OperatorRegistry::formal()).unwrap();
    assert_eq!(config.revision, 2);
    assert_eq!(config.name, "Unsaved");
    assert_eq!(config.stages[0].display_name, "Renamed stage");
    assert_eq!(config.decision_rule, DecisionRule::AlwaysFail);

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
