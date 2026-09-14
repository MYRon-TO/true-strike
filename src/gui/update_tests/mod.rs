use std::sync::Arc;

use super::*;
use crate::{
    app_controller::message::ColorTargetCandidate,
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, ModeSessionIdGenerator},
        time::UtcTimestamp,
    },
    scheme::NormalizedRoi,
};

fn candidate() -> ColorTargetCandidate {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
    ));
    ColorTargetCandidate::new(
        crate::application::authoring::AuthoringToken::new(
            ModeSessionIdGenerator::new().next(),
            1,
            frame.frame_id(),
            crate::domain::id::OperatorId::new("color_mean_match").unwrap(),
            Some(StageId::new("color").unwrap()),
        ),
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        frame,
        1.0,
        2.0,
        3.0,
        210.0,
        0.5,
        0.6,
        1,
    )
}

fn cleared_extracting_shell() -> Shell {
    let mut shell = Shell {
        command_in_flight: true,
        ..Shell::default()
    };
    assert!(
        shell
            .color_extraction
            .begin(StageId::new("color").unwrap(), 1)
    );
    shell.color_extraction = ColorExtractionState::Idle;
    shell
}

fn assert_late_response_unlocks(response: ExtractColorTargetResponse) {
    let mut shell = cleared_extracting_shell();
    let _ = update(&mut shell, Message::ColorTargetExtracted(response));
    assert!(!shell.command_in_flight);
    assert!(matches!(shell.color_extraction, ColorExtractionState::Idle));
    assert!(shell.modify_observation.is_none());

    let _ = update(
        &mut shell,
        Message::EditInsertField(ColorField::TargetS, "0.75".into()),
    );
    assert_eq!(shell.insert_form.target_s, "0.75");
    assert!(!shell.command_in_flight);
    assert!(shell.modify_observation.is_none());
}

fn assert_confirm_is_blocked_without_losing_candidate(mut shell: Shell) {
    let candidate = candidate();
    let source_frame = Arc::clone(&candidate.source_frame);
    shell.color_extraction = ColorExtractionState::Candidate(candidate);

    let task = update(&mut shell, Message::ConfirmColorTarget);

    assert_eq!(task.units(), 0);
    assert!(matches!(
        &shell.color_extraction,
        ColorExtractionState::Candidate(retained)
            if Arc::ptr_eq(&retained.source_frame, &source_frame)
    ));
    assert_eq!(
        shell.notice.as_deref(),
        Some("有其他命令正在处理，请稍后再应用候选")
    );
}

fn shape_template(seed: u16) -> crate::shape::template::ShapeTemplate {
    crate::shape::template::ShapeTemplate::new(
        640,
        432,
        (0..32)
            .map(|index| crate::shape::template::EdgePoint {
                x: index as u16,
                y: seed,
            })
            .collect(),
    )
    .unwrap()
}

fn shape_form() -> ShapeTemplateMatchForm {
    ShapeTemplateMatchForm {
        search_roi_x: "0.1".into(),
        search_roi_y: "0.2".into(),
        search_roi_width: "0.5".into(),
        search_roi_height: "0.6".into(),
        ..ShapeTemplateMatchForm::default()
    }
}

fn shape_candidate(
    existing: Option<StageId>,
) -> crate::app_controller::message::ShapeTemplateCandidate {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(2, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1280, 720, vec![9; 1280 * 720 * 3]).unwrap(),
    ));
    let thresholds = shape_form().authoring_values().unwrap().thresholds;
    let template = shape_template(0);
    let bounds = crate::application::authoring::PixelBounds {
        min_x: 0,
        min_y: 0,
        max_x: 31,
        max_y: 0,
    };
    crate::app_controller::message::ShapeTemplateCandidate::new(
        crate::application::authoring::AuthoringToken::new(
            ModeSessionIdGenerator::new().next(),
            4,
            frame.frame_id(),
            crate::domain::id::OperatorId::new("shape_template_match").unwrap(),
            existing,
        ),
        NormalizedRoi {
            x: 0.1,
            y: 0.2,
            width: 0.5,
            height: 0.6,
        },
        ShapePreprocessing {
            low_threshold: thresholds.low,
            high_threshold: thresholds.high,
        },
        crate::application::authoring::ShapeCandidatePreview {
            canonical_width: 640,
            canonical_height: 432,
            edge_points: template
                .edge_points()
                .iter()
                .map(|p| crate::application::authoring::PixelPoint {
                    x: u32::from(p.x),
                    y: u32::from(p.y),
                })
                .collect(),
            bounds,
            edge_count: 32,
            edge_density: 0.5,
            raw_edge_count: 40,
            border_filtered_edge_count: 8,
            border_filtered_edge_ratio: 0.2,
        },
        frame,
        template,
    )
}

fn shape_values() -> crate::scheme::operators::shape_template_match::authoring::AuthoringValues {
    shape_form().authoring_values().unwrap()
}

fn draft_with_shape() -> crate::app_controller::snapshot::DraftConfigSnapshot {
    let mut values = shape_values();
    values.thresholds = crate::shape::preprocess::EdgeThresholds { low: 10, high: 20 };
    super::project_test_draft(crate::app_controller::snapshot::DraftConfigSnapshot {
        editors: Default::default(),
        draft_version: 4,
        scheme_id: crate::domain::id::SchemeId::new("scheme").unwrap(),
        revision: 0,
        name: "draft".into(),
        stages: vec![crate::scheme::StageConfig {
            stage_id: StageId::new("shape").unwrap(),
            display_name: "Original".into(),
            operator_id: crate::domain::id::OperatorId::new("shape_template_match").unwrap(),
            enabled: false,
            parameters:
                crate::scheme::operators::shape_template_match::authoring::build_new_parameters(
                    shape_template(1),
                    values,
                )
                .unwrap(),
        }],
        decision_rule: crate::scheme::DecisionRule::AlwaysPass,
    })
}

const VALID_EMPTY: &[u8] = br#"{
  "format_version": 2, "scheme_id": "empty", "revision": 1,
  "name": "Empty", "stages": [], "decision_rule": { "kind": "always_pass" }
}"#;

async fn dispatched_shell() -> (
    Shell,
    tempfile::NamedTempFile,
    crate::camera::fake::FakeBarrier,
) {
    let barrier = crate::camera::fake::FakeBarrier::new();
    let image = crate::camera::fake::FakeSourceImage {
        width: 1,
        height: 1,
        stride: 3,
        format: crate::camera::fake::FakePixelFormat::Rgb8,
        bytes: vec![1, 2, 3],
    };
    let (factory, _) = crate::camera::fake::FakeCameraFactory::scripted(
        [
            crate::camera::fake::FakeCaptureStep::Image(image),
            crate::camera::fake::FakeCaptureStep::Block(barrier.clone()),
        ],
        false,
    );
    let mut started =
        crate::bootstrap::start_application_with_camera_factory(Arc::new(factory)).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    while started.snapshots.borrow().lifecycle != ApplicationLifecycle::Running {
        started.snapshots.changed().await.unwrap();
    }
    let response = started
        .client
        .enter_edit_mode(file.path().to_path_buf(), "camera-0".into())
        .await;
    assert!(
        matches!(response, EnterEditModeResponse::EnteredEditMode(_)),
        "{response:?}"
    );
    let snapshot = started.snapshots.borrow().clone();
    let mut shell = Shell {
        camera_device_id: Some("camera-0".into()),
        ..Shell::default()
    };
    shell.stage_selection.reconcile(&snapshot.screen);
    shell.edit_form = match &snapshot.screen {
        Screen::Edit(screen) => Some(EditFormState::from_snapshot(&screen.draft)),
        _ => panic!(),
    };
    shell.started = Some(GuiRuntime {
        client: started.client,
        snapshots: started.snapshots,
        latest_frame: started.latest_frame,
        _editor_catalog: started.editor_catalog,
        snapshot,
        _runtime: started.runtime,
    });
    (shell, file, barrier)
}

async fn cleanup_shell(mut shell: Shell, barrier: crate::camera::fake::FakeBarrier) {
    if let Some(runtime) = shell.started.take() {
        let client = runtime.client.clone();
        let shutdown = tokio::spawn(async move { client.shutdown().await });
        tokio::task::yield_now().await;
        barrier.release();
        let _ = shutdown.await;
        runtime._runtime.cleanup_for_test().await;
    }
}

#[tokio::test]
async fn app_controller_mode_bridge_without_camera_id_sends_no_command_and_shows_notice() {
    let (factory, receipts) = crate::camera::fake::FakeCameraFactory::scripted([], false);
    let started = crate::bootstrap::start_application_with_camera_factory(Arc::new(factory)).await;
    let snapshot = started.snapshots.borrow().clone();
    let mut shell = Shell {
        candidate_path: Some(std::path::PathBuf::from("selected.json")),
        started: Some(GuiRuntime {
            client: started.client,
            snapshots: started.snapshots,
            latest_frame: started.latest_frame,
            _editor_catalog: started.editor_catalog,
            snapshot,
            _runtime: started.runtime,
        }),
        ..Shell::default()
    };

    let edit = update(&mut shell, Message::EnterEdit);
    assert_eq!(edit.units(), 0);
    assert_eq!(shell.notice.as_deref(), Some("请先选择摄像头"));
    assert!(!shell.command_in_flight);
    assert!(receipts.try_recv().is_err());

    shell.notice = None;
    let production = update(&mut shell, Message::EnterProduction);
    assert_eq!(production.units(), 0);
    assert_eq!(shell.notice.as_deref(), Some("请先选择摄像头"));
    assert!(!shell.command_in_flight);
    assert!(receipts.try_recv().is_err());

    let runtime = shell.started.take().unwrap();
    runtime._runtime.cleanup_for_test().await;
}

mod color_extraction;
mod dispatch;
mod forms;
mod home_camera;
mod shape_confirm;
mod shape_edit;
