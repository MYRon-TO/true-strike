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
    ColorTargetCandidate {
        mode_session_id: ModeSessionIdGenerator::new().next(),
        source_draft_version: 1,
        source_frame_id: frame.frame_id(),
        source_frame: frame,
        stage_id: StageId::new("color").unwrap(),
        source_roi: NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        mean_r: 1.0,
        mean_g: 2.0,
        mean_b: 3.0,
        target_h_deg: 210.0,
        target_s: 0.5,
        target_v: 0.6,
        pixel_count: 1,
    }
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

#[test]
fn confirm_candidate_is_blocked_while_command_is_in_flight() {
    assert_confirm_is_blocked_without_losing_candidate(Shell {
        command_in_flight: true,
        ..Shell::default()
    });
}

#[test]
fn confirm_candidate_is_blocked_while_modify_observation_is_in_flight() {
    assert_confirm_is_blocked_without_losing_candidate(Shell {
        modify_observation: Some(ModifyObservation::start()),
        ..Shell::default()
    });
}

#[test]
fn late_candidate_after_local_cleanup_is_dropped_and_unlocks_edits() {
    let candidate = candidate();
    let weak_frame = Arc::downgrade(&candidate.source_frame);
    assert_late_response_unlocks(ExtractColorTargetResponse::Candidate(candidate));
    assert!(weak_frame.upgrade().is_none());
}

#[test]
fn late_failure_after_local_cleanup_unlocks_edits_without_retry_or_mutation() {
    assert_late_response_unlocks(ExtractColorTargetResponse::NoFrame);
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
    crate::app_controller::message::ShapeTemplateCandidate {
        mode_session_id: ModeSessionIdGenerator::new().next(),
        source_draft_version: 4,
        source_frame_id: frame.frame_id(),
        source_frame: frame,
        optional_source_stage_id: existing,
        search_roi: NormalizedRoi {
            x: 0.1,
            y: 0.2,
            width: 0.5,
            height: 0.6,
        },
        preprocessing: ShapePreprocessing {
            low_threshold: thresholds.low,
            high_threshold: thresholds.high,
        },
        template: shape_template(0),
        template_bounds: crate::shape::preprocess::ShapeTemplateBounds {
            min_x: 0,
            min_y: 0,
            max_x: 31,
            max_y: 0,
        },
        edge_count: 32,
        edge_density: 0.5,
    }
}

fn shape_values() -> crate::scheme::operators::shape_template_match::authoring::AuthoringValues {
    shape_form().authoring_values().unwrap()
}

fn draft_with_shape() -> crate::app_controller::snapshot::DraftConfigSnapshot {
    let mut values = shape_values();
    values.thresholds = crate::shape::preprocess::EdgeThresholds { low: 10, high: 20 };
    crate::app_controller::snapshot::DraftConfigSnapshot {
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
    }
}

#[test]
fn new_shape_confirmation_seam_builds_one_complete_insert_and_cancel_sends_zero() {
    let draft = crate::app_controller::snapshot::DraftConfigSnapshot {
        stages: vec![],
        ..draft_with_shape()
    };
    let candidate = shape_candidate(None);
    let mutation =
        update::candidate_mutation(&draft, &candidate, &shape_form(), "New Shape").unwrap();
    let DraftMutation::InsertStage {
        before_stage_id,
        stage,
    } = mutation
    else {
        panic!()
    };
    assert!(before_stage_id.is_none());
    assert_eq!(stage.display_name, "New Shape");
    assert!(stage.enabled);
    let parsed =
        crate::scheme::operators::shape_template_match::authoring::parse_authoring_parameters(
            &stage.parameters,
        )
        .unwrap();
    assert_eq!(parsed.template, candidate.template);
    assert_eq!(parsed.search_roi, candidate.search_roi);
    assert_eq!(parsed.thresholds.low, candidate.preprocessing.low_threshold);
    let mut shell = Shell::default();
    assert_eq!(update(&mut shell, Message::CancelShapeAuthoring).units(), 0);
    assert!(shell.modify_observation.is_none());
}

#[test]
fn new_shape_rejects_changed_roi_or_threshold_but_accepts_changed_six_match_values() {
    let candidate = shape_candidate(None);
    let mut form = shape_form();
    form.maximum_rotation_deg = "7".into();
    let parameters = update::new_candidate_parameters(&candidate, &form).unwrap();
    let parsed =
        crate::scheme::operators::shape_template_match::authoring::parse_authoring_parameters(
            &parameters,
        )
        .unwrap();
    assert_eq!(parsed.match_parameters.maximum_rotation_deg, 7.0);
    form.preprocessing.low_threshold = "65".into();
    assert!(update::new_candidate_parameters(&candidate, &form).is_err());
}

#[test]
fn existing_confirmation_is_one_replace_and_preserves_identity_enabled_and_six_values() {
    let draft = draft_with_shape();
    let stage = &draft.stages[0];
    let before =
        crate::scheme::operators::shape_template_match::authoring::parse_authoring_parameters(
            &stage.parameters,
        )
        .unwrap();
    let candidate = shape_candidate(Some(stage.stage_id.clone()));
    let mutation =
        update::candidate_mutation(&draft, &candidate, &shape_form(), "ignored").unwrap();
    let DraftMutation::ReplaceStageParameters {
        stage_id,
        parameters,
    } = mutation
    else {
        panic!()
    };
    assert_eq!(stage_id, stage.stage_id);
    assert_eq!(stage.display_name, "Original");
    assert!(!stage.enabled);
    let after =
        crate::scheme::operators::shape_template_match::authoring::parse_authoring_parameters(
            &parameters,
        )
        .unwrap();
    assert_eq!(after.match_parameters, before.match_parameters);
    assert_eq!(after.template, candidate.template);
}

#[test]
fn ordinary_shape_edit_is_one_replace_and_preserves_template() {
    let draft = draft_with_shape();
    let before =
        crate::scheme::operators::shape_template_match::authoring::parse_authoring_parameters(
            &draft.stages[0].parameters,
        )
        .unwrap();
    let mutation = update::ordinary_shape_mutation(&draft.stages[0], &shape_form()).unwrap();
    let DraftMutation::ReplaceStageParameters { parameters, .. } = mutation else {
        panic!()
    };
    let after =
        crate::scheme::operators::shape_template_match::authoring::parse_authoring_parameters(
            &parameters,
        )
        .unwrap();
    assert_eq!(after.template, before.template);
}

#[test]
fn shape_response_wiring_retains_fixed_source_frame_and_busy_state_blocks_edits() {
    let candidate = shape_candidate(None);
    let fixed = Arc::clone(&candidate.source_frame);
    let mut shell = Shell::default();
    assert!(
        shell
            .shape_authoring
            .begin_new_roi(candidate.mode_session_id, 4, false)
    );
    let generation = shell
        .shape_authoring
        .begin_extraction(
            candidate.mode_session_id,
            4,
            ShapeExtractionSource::NewStage {
                search_roi: candidate.search_roi,
                preprocessing: candidate.preprocessing,
            },
            false,
        )
        .unwrap();
    let old = shell.shape_form.maximum_rotation_deg.clone();
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "8".into()),
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, old);
    shell.command_in_flight = true;
    let _ = update(
        &mut shell,
        Message::ShapeExtracted(
            generation,
            ExtractShapeTemplateResponse::Candidate(candidate),
        ),
    );
    assert!(Arc::ptr_eq(
        &shell.shape_authoring.candidate().unwrap().source_frame,
        &fixed
    ));
    shell.command_in_flight = true;
    let old = shell.shape_form.maximum_rotation_deg.clone();
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "9".into()),
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, old);
}

#[test]
fn existing_shape_roi_interaction_updates_only_local_form_and_creates_no_mutation() {
    let draft = draft_with_shape();
    let stage_id = draft.stages[0].stage_id.clone();
    let screen = EditScreenSnapshot {
        mode_session_id: ModeSessionIdGenerator::new().next(),
        config_path: std::path::PathBuf::from("draft.json"),
        draft,
        presentation: None,
    };
    let mut shell = Shell::default();
    let selected_shape = screen.draft.stages.iter().any(|stage| {
        stage.stage_id == stage_id && stage.operator_id.as_str() == "shape_template_match"
    });
    let changed = interaction::apply_local_shape_roi(
        &mut shell,
        selected_shape,
        preview_geometry::NormalizedRect {
            x: 0.2,
            y: 0.3,
            width: 0.4,
            height: 0.5,
        },
    );
    assert!(changed);
    assert_eq!(shell.shape_form.search_roi_x, "0.2");
    assert_eq!(shell.shape_form.search_roi_height, "0.5");
    assert!(!shell.command_in_flight);
    assert!(shell.modify_observation.is_none());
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
        crate::lifecycle::start_application_with_camera_factory(Arc::new(factory)).await;
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), VALID_EMPTY).unwrap();
    while started.snapshots.borrow().lifecycle != ApplicationLifecycle::Running {
        started.snapshots.changed().await.unwrap();
    }
    let response = started
        .client
        .enter_edit_mode(file.path().to_path_buf())
        .await;
    assert!(
        matches!(response, EnterEditModeResponse::EnteredEditMode(_)),
        "{response:?}"
    );
    let snapshot = started.snapshots.borrow().clone();
    let mut shell = Shell::default();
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
async fn confirm_shape_candidate_message_dispatches_exactly_one_mutation_task() {
    let (mut shell, _file, barrier) = dispatched_shell().await;
    let Screen::Edit(screen) = &shell.started.as_ref().unwrap().snapshot.screen else {
        panic!()
    };
    let (session, version) = (screen.mode_session_id, screen.draft.draft_version);
    let mut candidate = shape_candidate(None);
    candidate.mode_session_id = session;
    candidate.source_draft_version = version;
    assert!(shell.shape_authoring.begin_new_roi(session, version, false));
    let generation = shell
        .shape_authoring
        .begin_extraction(
            session,
            version,
            ShapeExtractionSource::NewStage {
                search_roi: candidate.search_roi,
                preprocessing: candidate.preprocessing,
            },
            false,
        )
        .unwrap();
    assert!(shell.shape_authoring.receive(generation, candidate));
    shell.shape_form = shape_form();
    let task = update(&mut shell, Message::ConfirmShapeCandidate);
    assert_eq!(task.units(), 1);
    assert!(matches!(
        shell.shape_authoring,
        ShapeAuthoringState::ApplyingInsert { .. }
    ));
    assert!(shell.modify_observation.is_some());
    cleanup_shell(shell, barrier).await;
}

#[tokio::test]
async fn existing_shape_roi_messages_dispatch_to_local_form_without_mutation() {
    let (mut shell, _file, barrier) = dispatched_shell().await;
    shell.preview = Some(frames::preview_frame_image(
        &shape_candidate(None).source_frame,
    ));
    let runtime = shell.started.as_mut().unwrap();
    let Screen::Edit(screen) = &mut runtime.snapshot.screen else {
        panic!()
    };
    screen.draft = draft_with_shape();
    shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
    let stage_id = screen.draft.stages[0].stage_id.clone();
    let screen_snapshot = screen.clone();
    shell.stage_selection.reconcile(&runtime.snapshot.screen);
    shell.stage_selection.select(stage_id);
    assert_eq!(
        shape_authoring_view::placement_for_selected(&shell, &screen_snapshot),
        Some(shape_authoring_view::AuthoringPlacement::ExistingStage)
    );
    assert_eq!(
        shape_authoring_view::placement_for_selected(&Shell::default(), &screen_snapshot),
        None
    );
    assert_eq!(
        interaction::handle(&mut shell, Message::RoiPressed(iced::Point::new(0.1, 0.2)))
            .unwrap()
            .units(),
        0
    );
    assert_eq!(
        interaction::handle(&mut shell, Message::RoiMoved(iced::Point::new(0.3, 0.6)))
            .unwrap()
            .units(),
        0
    );
    assert_eq!(
        shell.roi_selection.temporary_rect(),
        preview_geometry::drag_rect(iced::Point::new(0.1, 0.2), iced::Point::new(0.3, 0.6))
    );
    assert_eq!(
        interaction::handle(
            &mut shell,
            Message::RoiReleased(Some(iced::Point::new(0.5, 0.7)))
        )
        .unwrap()
        .units(),
        0
    );
    let x: f64 = shell.shape_form.search_roi_x.parse().unwrap();
    let height: f64 = shell.shape_form.search_roi_height.parse().unwrap();
    assert!((x - 0.1).abs() < 1e-6);
    assert!((height - 0.5).abs() < 1e-6);
    assert!(!shell.command_in_flight);
    assert!(shell.modify_observation.is_none());
    assert!(matches!(
        shell.roi_selection,
        RoiSelection::LocalShapePending { .. }
    ));
    assert_eq!(
        shell.roi_selection.temporary_rect(),
        preview_geometry::drag_rect(iced::Point::new(0.1, 0.2), iced::Point::new(0.5, 0.7))
    );
    let _ = update(&mut shell, Message::CancelShapeAuthoring);
    assert!(matches!(shell.roi_selection, RoiSelection::Idle));
    let _ = update(&mut shell, Message::BeginNewShape);
    let _ =
        interaction::handle(&mut shell, Message::RoiPressed(iced::Point::new(0.2, 0.2))).unwrap();
    assert!(matches!(
        shell.roi_selection,
        RoiSelection::Dragging {
            ref stage_id,
            local_shape_source: Some(roi::LocalShapeRoiSource::NewStage { .. }),
            ..
        } if stage_id.as_str() == "shape_new_roi"
    ));
    cleanup_shell(shell, barrier).await;
}

#[test]
fn new_and_candidate_forms_are_editable_but_extracting_is_locked() {
    let session = ModeSessionIdGenerator::new().next();
    let mut shell = Shell {
        shape_form: shape_form(),
        ..Shell::default()
    };
    assert!(shell.shape_authoring.begin_new_roi(session, 4, false));
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::LowThreshold, "70".into()),
    );
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "7".into()),
    );
    assert_eq!(shell.shape_form.preprocessing.low_threshold, "70");
    assert_eq!(shell.shape_form.maximum_rotation_deg, "7");
    shell.shape_form = shape_form();
    let mut candidate = shape_candidate(None);
    candidate.mode_session_id = session;
    let generation = shell
        .shape_authoring
        .begin_extraction(
            session,
            4,
            ShapeExtractionSource::NewStage {
                search_roi: candidate.search_roi,
                preprocessing: candidate.preprocessing,
            },
            false,
        )
        .unwrap();
    let before = shell.shape_form.maximum_rotation_deg.clone();
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "8".into()),
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, before);
    assert!(shell.shape_authoring.receive(generation, candidate));
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "9".into()),
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, "9");
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::SearchRoiX, "0.3".into()),
    );
    assert!(
        update::new_candidate_parameters(
            shell.shape_authoring.candidate().unwrap(),
            &shell.shape_form
        )
        .is_err()
    );
}

#[tokio::test]
async fn begin_new_shape_resets_stale_existing_values_once_to_production_defaults() {
    let (mut shell, _file, barrier) = dispatched_shell().await;
    shell.shape_form = shape_form();
    shell.shape_form.maximum_rotation_deg = "99".into();
    shell.shape_display_name = "stale existing name".into();

    assert_eq!(update(&mut shell, Message::BeginNewShape).units(), 0);
    assert!(matches!(
        shell.shape_authoring,
        ShapeAuthoringState::SelectingNewStageRoi { .. }
    ));
    assert_eq!(shell.shape_form, ShapeTemplateMatchForm::default());
    assert!(shell.shape_display_name.is_empty());

    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "7".into()),
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, "7");
    assert_eq!(update(&mut shell, Message::BeginNewShape).units(), 0);
    assert_eq!(shell.shape_form.maximum_rotation_deg, "7");
    cleanup_shell(shell, barrier).await;
}

#[test]
fn cancel_extract_message_invalidates_generation_and_late_candidate_is_dropped() {
    let session = ModeSessionIdGenerator::new().next();
    let mut candidate = shape_candidate(None);
    candidate.mode_session_id = session;
    candidate.source_draft_version = 4;
    let source = ShapeExtractionSource::NewStage {
        search_roi: candidate.search_roi,
        preprocessing: candidate.preprocessing,
    };
    let mut shell = Shell::default();
    assert!(shell.shape_authoring.begin_new_roi(session, 4, false));
    let generation = shell
        .shape_authoring
        .begin_extraction(session, 4, source, false)
        .unwrap();
    shell.command_in_flight = true;

    assert_eq!(update(&mut shell, Message::CancelShapeAuthoring).units(), 0);
    assert!(shell.shape_authoring.is_idle());
    assert!(shell.modify_observation.is_none());

    assert_eq!(
        update(
            &mut shell,
            Message::ShapeExtracted(
                generation,
                ExtractShapeTemplateResponse::Candidate(candidate)
            )
        )
        .units(),
        0
    );
    assert!(shell.shape_authoring.is_idle());
    assert!(shell.modify_observation.is_none());
    assert!(!shell.command_in_flight);
}

#[test]
fn new_stage_local_roi_identity_is_not_tied_to_selected_stage() {
    let session = ModeSessionIdGenerator::new().next();
    let roi = preview_geometry::NormalizedRect {
        x: 0.1,
        y: 0.2,
        width: 0.3,
        height: 0.4,
    };
    let selection = RoiSelection::LocalShapePending {
        mode_session_id: session,
        stage_id: StageId::new("shape_new_roi").unwrap(),
        pending_roi: roi,
        preview_size: Some((640, 480)),
        source: roi::LocalShapeRoiSource::NewStage {
            source_draft_version: 7,
        },
    };
    let mut screen = EditScreenSnapshot {
        mode_session_id: session,
        config_path: std::path::PathBuf::from("draft.json"),
        draft: draft_with_shape(),
        presentation: None,
    };
    screen.draft.draft_version = 7;
    assert!(!refresh::roi_selection_stale(
        &selection,
        &screen,
        None,
        Some((640, 480))
    ));
    assert!(refresh::roi_selection_stale(
        &selection,
        &screen,
        None,
        Some((800, 600))
    ));
    screen.draft.draft_version = 8;
    assert!(refresh::roi_selection_stale(
        &selection,
        &screen,
        None,
        Some((640, 480))
    ));
    assert_eq!(selection.temporary_rect(), Some(roi));
    assert!(matches!(
        selection,
        RoiSelection::LocalShapePending {
            source: roi::LocalShapeRoiSource::NewStage {
                source_draft_version: 7
            },
            ..
        }
    ));
}
