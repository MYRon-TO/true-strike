#[allow(dead_code)]
mod support;

use std::sync::{Arc, Condvar, Mutex};

use true_strike_application as true_strike;

use true_strike::{
    app_controller::{
        message::{
            EnterEditModeResponse, ModifyDraftResponse, SaveDraftResponse,
            StartTestInspectionResponse, ValidateDraftResponse,
        },
        snapshot::Screen,
    },
    camera::adapter::{
        CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraOpenError, CapturedImage,
    },
    domain::id::{DecisionFieldId, StageId},
    domain::time::UtcClock,
    scheme::{DecisionRule, DraftMutation, Expression},
};
use true_strike_bin::test_support::start_application_with_camera_factory;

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
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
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

#[tokio::test]
async fn invalid_reference_draft_is_staged_but_rejected_by_validation_save_and_test() {
    let gate = FrameGate::default();
    let application =
        start_application_with_camera_factory(Arc::new(FakeFactory(gate.clone()))).await;
    let directory = support::temp_directory();
    let path = directory.path().join("invalid-reference.json");
    support::write_utf8(
        &path,
        r#"{
  "format_version": 2,
  "scheme_id": "invalid_reference",
  "revision": 1,
  "name": "Invalid reference",
  "stages": [
    {"stage_id":"stage_a","display_name":"Only stage","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.1,"y":0.1,"width":0.8,"height":0.8},"target":{"h_deg":120.0,"s":0.5,"v":0.5},"tolerance":{"h_deg":10.0,"s":0.1,"v":0.1}}}
  ],
  "decision_rule": {"kind":"always_pass"}
}"#,
    )
    .unwrap();
    assert!(matches!(
        application
            .client
            .enter_edit_mode(path.clone(), "camera-0".into())
            .await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));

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
        application.client.start_test_inspection().await,
        StartTestInspectionResponse::ConfigInvalid { ref code, .. }
            if code == "decision_rule.reference_stage_not_found"
    ));
    assert!(matches!(
        application.snapshots.borrow().screen,
        Screen::Edit(ref edit) if edit.draft.draft_version == 1
    ));

    gate.publish();
    assert_eq!(
        application.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(application.runtime);
}
