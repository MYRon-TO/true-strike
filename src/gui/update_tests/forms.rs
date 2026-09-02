use super::*;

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

    shell.selected_new_operator = Some(
        crate::domain::id::OperatorId::new(shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID)
            .unwrap(),
    );
    assert_eq!(update(&mut shell, Message::AddSelectedOperator).units(), 0);
    assert!(matches!(
        shell.shape_authoring,
        ShapeAuthoringState::SelectingNewStageRoi { .. }
    ));
    assert_eq!(shell.shape_form, ShapeTemplateMatchForm::default());
    assert_eq!(shell.shape_display_name, "轮廓阶段");

    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "7".into()),
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, "7");
    assert_eq!(update(&mut shell, Message::AddSelectedOperator).units(), 0);
    assert_eq!(shell.shape_form.maximum_rotation_deg, "7");
    cleanup_shell(shell, barrier).await;
}

#[test]
fn new_color_roi_updates_only_the_insert_form() {
    let mut shell = Shell {
        new_stage_editor: Some(operator_editor::OperatorEditorKind::ColorMeanMatch),
        ..Shell::default()
    };
    let roi = preview_geometry::NormalizedRect {
        x: 0.1,
        y: 0.2,
        width: 0.3,
        height: 0.4,
    };

    assert!(interaction::apply_local_roi(
        &mut shell,
        roi::LocalRoiSource::NewColor {
            source_draft_version: 0,
        },
        roi,
    ));
    assert_eq!(shell.insert_form.roi_x, "0.1");
    assert_eq!(shell.insert_form.roi_y, "0.2");
    assert_eq!(shell.insert_form.roi_width, "0.3");
    assert_eq!(shell.insert_form.roi_height, "0.4");
    assert!(shell.modify_observation.is_none());
    assert!(!shell.command_in_flight);
}

#[test]
fn tolerance_mode_and_percent_messages_are_local_and_preserve_nonmapped_fields() {
    use crate::gui::tolerance::{ToleranceEditMode, TolerancePercentState};
    let color = crate::gui::form::ColorMeanMatchForm {
        roi_x: "0.125".into(),
        target_h_deg: "123".into(),
        ..Default::default()
    };
    let mut shell = Shell {
        edit_form: Some(EditFormState {
            source_version: 9,
            name: "draft".into(),
            stages: vec![edit::StageFormState {
                stage_id: StageId::new("color").unwrap(),
                display_name: "color".into(),
                enabled: true,
                parameters: Some(color),
            }],
            decision_rule: DecisionRuleForm::AlwaysPass,
        }),
        shape_form: shape_form(),
        ..Shell::default()
    };
    let color_before = shell.edit_form.as_ref().unwrap().stages[0]
        .parameters
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(
        update(
            &mut shell,
            Message::SetStageToleranceMode(0, ToleranceEditMode::Detailed)
        )
        .units(),
        0
    );
    assert_eq!(
        update(
            &mut shell,
            Message::SetStageToleranceMode(0, ToleranceEditMode::Simplified)
        )
        .units(),
        0
    );
    assert_eq!(
        update(&mut shell, Message::SetStageTolerancePercent(0, 80)).units(),
        0
    );
    let color_after = shell.edit_form.as_ref().unwrap().stages[0]
        .parameters
        .as_ref()
        .unwrap();
    assert_eq!(color_after.roi_x, color_before.roi_x);
    assert_eq!(color_after.target_h_deg, color_before.target_h_deg);
    assert_eq!(
        color_after.tolerance_percent_state,
        TolerancePercentState::Mapped(80)
    );
    assert!(!shell.command_in_flight && shell.modify_observation.is_none());

    let shape_before = shell.shape_form.clone();
    assert_eq!(
        update(
            &mut shell,
            Message::SetShapeToleranceMode(ToleranceEditMode::Detailed)
        )
        .units(),
        0
    );
    assert_eq!(
        update(
            &mut shell,
            Message::SetShapeToleranceMode(ToleranceEditMode::Simplified)
        )
        .units(),
        0
    );
    assert_eq!(
        update(&mut shell, Message::SetShapeTolerancePercent(80)).units(),
        0
    );
    assert_eq!(shell.shape_form.search_roi_x, shape_before.search_roi_x);
    assert_eq!(shell.shape_form.preprocessing, shape_before.preprocessing);
    assert_eq!(
        shell.shape_form.maximum_rotation_deg,
        shape_before.maximum_rotation_deg
    );
    assert_eq!(
        shell.shape_form.tolerance_percent_state,
        TolerancePercentState::Mapped(80)
    );
    assert!(!shell.command_in_flight && shell.modify_observation.is_none());
}

#[test]
fn custom_tolerance_mode_switch_remains_custom_and_preserves_every_field() {
    use crate::gui::tolerance::{ToleranceEditMode, TolerancePercentState};
    let mut shell = Shell {
        insert_form: crate::gui::form::ColorMeanMatchForm {
            tolerance_h_deg: "12.34".into(),
            tolerance_percent_state: TolerancePercentState::Custom,
            ..Default::default()
        },
        ..Default::default()
    };
    let color_before = shell.insert_form.parameters().unwrap_err();
    let snapshot = shell.insert_form.clone();
    assert_eq!(
        update(
            &mut shell,
            Message::SetInsertToleranceMode(ToleranceEditMode::Detailed)
        )
        .units(),
        0
    );
    assert_eq!(
        update(
            &mut shell,
            Message::SetInsertToleranceMode(ToleranceEditMode::Simplified)
        )
        .units(),
        0
    );
    assert_eq!(
        shell.insert_form.tolerance_percent_state,
        TolerancePercentState::Custom
    );
    assert_eq!(shell.insert_form.roi_x, snapshot.roi_x);
    assert_eq!(shell.insert_form.target_s, snapshot.target_s);
    assert_eq!(shell.insert_form.tolerance_h_deg, snapshot.tolerance_h_deg);
    assert_eq!(shell.insert_form.parameters().unwrap_err(), color_before);
    assert!(!shell.command_in_flight && shell.modify_observation.is_none());
}

#[tokio::test]
async fn new_color_candidate_is_applied_only_to_the_insert_form() {
    let (mut shell, _file, barrier) = dispatched_shell().await;
    let Screen::Edit(screen) = &shell.started.as_ref().unwrap().snapshot.screen else {
        panic!("expected edit mode")
    };
    let stage_id =
        operator_editor::generate_stage_id_for(&screen.draft, form::COLOR_MEAN_MATCH_OPERATOR_ID);
    let mut extracted = candidate();
    extracted.mode_session_id = screen.mode_session_id;
    extracted.source_draft_version = screen.draft.draft_version;
    extracted.stage_id = stage_id.clone();
    extracted.target_h_deg = 123.0;
    extracted.target_s = 0.45;
    extracted.target_v = 0.67;
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
    shell.insert_form.roi_x = "0.11".into();
    shell.insert_form.roi_y = "0.22".into();
    shell.insert_form.roi_width = "0.33".into();
    shell.insert_form.roi_height = "0.44".into();
    shell.insert_form.tolerance_h_deg = "27".into();
    shell.insert_form.tolerance_s = "0.23".into();
    shell.insert_form.tolerance_v = "0.19".into();
    let before_roi = (
        shell.insert_form.roi_x.clone(),
        shell.insert_form.roi_y.clone(),
        shell.insert_form.roi_width.clone(),
        shell.insert_form.roi_height.clone(),
    );
    let before_tolerance = (
        shell.insert_form.tolerance_h_deg.clone(),
        shell.insert_form.tolerance_s.clone(),
        shell.insert_form.tolerance_v.clone(),
    );
    assert!(
        shell
            .color_extraction
            .begin(stage_id, screen.draft.draft_version)
    );
    assert!(shell.color_extraction.receive(extracted));

    assert_eq!(update(&mut shell, Message::ConfirmColorTarget).units(), 0);
    assert_eq!(shell.insert_form.target_h_deg, "123");
    assert_eq!(shell.insert_form.target_s, "0.45");
    assert_eq!(shell.insert_form.target_v, "0.67");
    assert_eq!(
        (
            shell.insert_form.roi_x.clone(),
            shell.insert_form.roi_y.clone(),
            shell.insert_form.roi_width.clone(),
            shell.insert_form.roi_height.clone(),
        ),
        before_roi
    );
    assert_eq!(
        (
            shell.insert_form.tolerance_h_deg.clone(),
            shell.insert_form.tolerance_s.clone(),
            shell.insert_form.tolerance_v.clone(),
        ),
        before_tolerance
    );
    assert!(matches!(shell.color_extraction, ColorExtractionState::Idle));
    assert!(shell.modify_observation.is_none());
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
    let selection = RoiSelection::LocalPending {
        mode_session_id: session,
        stage_id: StageId::new("shape_new_roi").unwrap(),
        pending_roi: roi,
        preview_size: Some((640, 480)),
        source: roi::LocalRoiSource::NewShape {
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
        RoiSelection::LocalPending {
            source: roi::LocalRoiSource::NewShape {
                source_draft_version: 7
            },
            ..
        }
    ));
}
