#[path = "support/channel.rs"]
mod channel;
#[allow(dead_code)]
mod support;

use std::sync::{Arc, Condvar, Mutex};

use true_strike_application as true_strike;

use true_strike::{
    app_controller::{
        message::{
            EnterEditModeResponse, ExtractColorTargetResponse, InspectionScope,
            ModifyDraftResponse, ReturnHomeResponse, SaveDraftResponse,
            StartTestInspectionResponse,
        },
        snapshot::Screen,
    },
    application::runtime::ApplicationPort,
    camera::adapter::{
        CameraAdapterError, CameraDevice, CameraDeviceFactory, CameraOpenError, CapturedImage,
    },
    domain::{id::StageId, time::UtcClock},
    inspection::{
        presentation::InspectionPresentationOutcome,
        result::{InspectionDecision, MeasurementValue, ScopeResult},
    },
    scheme::{DraftMutation, FiniteF64, ParameterValue, decode},
};
use true_strike_bin::test_support::start_application_with_camera_factory;

#[derive(Clone)]
struct FrameSource(Arc<(Mutex<Option<[u8; 3]>>, Condvar)>);

impl FrameSource {
    fn waiting() -> Self {
        Self(Arc::new((Mutex::new(None), Condvar::new())))
    }

    fn publish(&self, color: [u8; 3]) {
        let (value, changed) = &*self.0;
        *value.lock().unwrap() = Some(color);
        changed.notify_all();
    }
}

struct FakeFactory(FrameSource);
impl CameraDeviceFactory for FakeFactory {
    fn enumerate(&self) -> support::Enumeration {
        support::cameras()
    }
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        Ok(Box::new(FakeCamera(self.0.clone())))
    }
}

struct FakeCamera(FrameSource);
impl CameraDevice for FakeCamera {
    fn capture(&mut self, clock: &dyn UtcClock) -> Result<CapturedImage, CameraAdapterError> {
        let (value, changed) = &*self.0.0;
        let mut value = value.lock().unwrap();
        while value.is_none() {
            value = changed.wait(value).unwrap();
        }
        let color = value.unwrap();
        Ok(CapturedImage {
            captured_at: clock.now().map_err(CameraAdapterError::ClockFailed)?,
            width: 2,
            height: 2,
            pixels: color.repeat(4),
        })
    }

    fn close(&mut self) -> Result<(), CameraAdapterError> {
        Ok(())
    }
}

fn config(target: [f64; 3], tolerance: [f64; 3]) -> String {
    format!(
        r#"{{
  "format_version":3,"scheme_id":"color_workflow","revision":1,"name":"Color workflow",
  "channels":[{{"channel_id":"main","display_name":"Main","stages":[{{"stage_id":"color","display_name":"Color stage","operator_id":"color_mean_match","enabled":true,
    "parameters":{{"roi":{{"x":0.25,"y":0.25,"width":0.5,"height":0.5}},
      "target":{{"h_deg":{:.6},"s":{:.6},"v":{:.6}}},
      "tolerance":{{"h_deg":{:.6},"s":{:.6},"v":{:.6}}}}}}}]}}],
  "decision_rule":{{"kind":"expression","expression":{{"kind":"stage_output_ref","stage_id":"color","field_id":"matched"}}}}
}}"#,
        target[0], target[1], target[2], tolerance[0], tolerance[1], tolerance[2]
    )
}

async fn enter(app: &ApplicationPort, contents: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let directory = support::temp_directory();
    let path = directory.path().join("color.json");
    support::write_utf8(&path, contents).unwrap();
    let response = app.client.enter_edit_mode(path.clone()).await;
    assert!(
        matches!(response, EnterEditModeResponse::EnteredEditMode(_)),
        "{response:?}"
    );
    channel::open_main(app).await;
    (directory, path)
}

async fn wait_for_frame(app: &ApplicationPort) {
    while app.latest_frame.latest(&channel::main_channel()).is_none() {
        tokio::task::yield_now().await;
    }
}

async fn wait_for_test(app: &mut ApplicationPort) {
    loop {
        if matches!(&app.snapshots.borrow().screen, Screen::Edit(edit) if edit.presentation.is_some())
        {
            return;
        }
        app.snapshots.changed().await.unwrap();
    }
}

fn field<'a>(parameters: &'a ParameterValue, name: &str) -> &'a ParameterValue {
    let ParameterValue::Object(fields) = parameters else {
        panic!("object expected")
    };
    &fields.iter().find(|(key, _)| key == name).unwrap().1
}

#[tokio::test]
async fn extraction_confirm_test_save_and_reload_is_one_authoritative_change() {
    let frames = FrameSource::waiting();
    let mut app =
        start_application_with_camera_factory(Arc::new(FakeFactory(frames.clone()))).await;
    let (_directory, path) = enter(&app, &config([0.0, 0.0, 0.0], [7.0, 0.03, 0.04])).await;
    let stage_id = StageId::new("color").unwrap();

    assert_eq!(
        app.client.extract_color_target(0, stage_id.clone()).await,
        ExtractColorTargetResponse::NoFrame
    );
    assert!(matches!(
        app.client.extract_color_target(9, stage_id.clone()).await,
        ExtractColorTargetResponse::DraftVersionConflict {
            expected: 9,
            actual: 0
        }
    ));

    frames.publish([0, 255, 0]);
    wait_for_frame(&app).await;
    let ExtractColorTargetResponse::Candidate(candidate) =
        app.client.extract_color_target(0, stage_id.clone()).await
    else {
        panic!("candidate expected")
    };
    assert_eq!(candidate.token().draft_version(), 0);
    assert_eq!(candidate.source_roi.x, 0.25);

    let original = match &app.snapshots.borrow().screen {
        Screen::Edit(edit) => edit.draft.channels[0].stages[0].parameters.clone(),
        _ => panic!("edit expected"),
    };
    let mut replacement = original.clone();
    let ParameterValue::Object(fields) = &mut replacement else {
        panic!("object")
    };
    fields
        .iter_mut()
        .find(|(key, _)| key == "target")
        .unwrap()
        .1 = ParameterValue::Object(vec![
        (
            "h_deg".into(),
            ParameterValue::Float64(FiniteF64::new(candidate.target_h_deg).unwrap()),
        ),
        (
            "s".into(),
            ParameterValue::Float64(FiniteF64::new(candidate.target_s).unwrap()),
        ),
        (
            "v".into(),
            ParameterValue::Float64(FiniteF64::new(candidate.target_v).unwrap()),
        ),
    ]);
    assert_eq!(
        app.client
            .modify_draft(
                0,
                DraftMutation::ReplaceStageParameters {
                    stage_id: stage_id.clone(),
                    parameters: replacement,
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert_eq!(
        field(&original, "roi"),
        field(
            &match &app.snapshots.borrow().screen {
                Screen::Edit(e) => e.draft.channels[0].stages[0].parameters.clone(),
                _ => panic!(),
            },
            "roi"
        )
    );
    assert_eq!(
        field(&original, "tolerance"),
        field(
            &match &app.snapshots.borrow().screen {
                Screen::Edit(e) => e.draft.channels[0].stages[0].parameters.clone(),
                _ => panic!(),
            },
            "tolerance"
        )
    );

    assert!(matches!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(_)
    ));
    wait_for_test(&mut app).await;
    {
        let snapshot = app.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!()
        };
        let InspectionPresentationOutcome::Completed(output) =
            edit.presentation.as_ref().unwrap().outcome()
        else {
            panic!()
        };
        let measured_h = output.channels[0]
            .measurements
            .iter()
            .find(|m| m.field_id.as_str() == "mean_h_deg")
            .unwrap();
        assert!(
            matches!(measured_h.value, MeasurementValue::Float64(v) if (v.get() - candidate.target_h_deg).abs() < 1e-12)
        );
        assert_eq!(
            output.scope_result,
            ScopeResult::Workpiece(InspectionDecision::Pass)
        );
        assert_eq!(
            output.channels[0].measurements.len(),
            10,
            "candidate adds no inspection measurements"
        );
    }

    assert!(matches!(
        app.client.save_draft().await,
        SaveDraftResponse::DraftSaved {
            draft_version: 2,
            ..
        }
    ));
    let saved = decode(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        field(&saved.channels[0].stages[0].parameters, "roi"),
        field(&original, "roi")
    );
    assert_eq!(
        field(&saved.channels[0].stages[0].parameters, "tolerance"),
        field(&original, "tolerance")
    );
    assert_ne!(
        field(&saved.channels[0].stages[0].parameters, "target"),
        field(&original, "target")
    );
    assert_eq!(
        app.client.return_home().await,
        ReturnHomeResponse::ReturnedHome
    );
    assert!(matches!(
        app.client.enter_edit_mode(path).await,
        EnterEditModeResponse::EnteredEditMode(_)
    ));
    {
        let snapshot = app.snapshots.borrow();
        let Screen::Edit(reloaded) = &snapshot.screen else {
            panic!()
        };
        assert_eq!(
            reloaded.draft.channels[0].stages[0].parameters,
            saved.channels[0].stages[0].parameters
        );
    }
    assert_eq!(
        app.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(app.runtime);
}

#[tokio::test]
async fn achromatic_matching_ignores_hue_but_still_rejects_value_error() {
    let frames = FrameSource::waiting();
    let mut app =
        start_application_with_camera_factory(Arc::new(FakeFactory(frames.clone()))).await;
    let (_directory, _path) = enter(
        &app,
        &config([240.0, 0.0, 128.0 / 255.0], [1.0, 0.01, 0.01]),
    )
    .await;
    frames.publish([128, 128, 128]);
    wait_for_frame(&app).await;
    assert!(matches!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(_)
    ));
    wait_for_test(&mut app).await;
    {
        let snapshot = app.snapshots.borrow();
        let Screen::Edit(edit) = &snapshot.screen else {
            panic!()
        };
        let InspectionPresentationOutcome::Completed(output) =
            edit.presentation.as_ref().unwrap().outcome()
        else {
            panic!()
        };
        assert_eq!(
            output.scope_result,
            ScopeResult::Workpiece(InspectionDecision::Pass)
        );
    }

    let parameters = config([240.0, 0.0, 0.7], [1.0, 0.01, 0.01]);
    let parsed = decode(parameters.as_bytes()).unwrap().channels[0]
        .stages
        .remove(0)
        .parameters;
    assert_eq!(
        app.client
            .modify_draft(
                0,
                DraftMutation::ReplaceStageParameters {
                    stage_id: StageId::new("color").unwrap(),
                    parameters: parsed
                }
            )
            .await,
        ModifyDraftResponse::DraftModified(1)
    );
    assert!(matches!(
        app.client
            .start_test_inspection(InspectionScope::Workpiece)
            .await,
        StartTestInspectionResponse::InspectionAccepted(_)
    ));
    loop {
        app.snapshots.changed().await.unwrap();
        let Screen::Edit(edit) = &app.snapshots.borrow().screen else {
            continue;
        };
        if let Some(presentation) = &edit.presentation
            && let InspectionPresentationOutcome::Completed(output) = presentation.outcome()
            && output.scope_result == ScopeResult::Workpiece(InspectionDecision::Fail)
        {
            break;
        }
    }
    assert_eq!(
        app.client.shutdown().await,
        true_strike::app_controller::message::ShutdownCompleted
    );
    drop(app.runtime);
}
