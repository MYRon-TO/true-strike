use super::*;

#[cfg(test)]
#[tokio::test]
async fn new_and_candidate_forms_are_editable_but_extracting_is_locked() {
    let (mut shell, _sender) = edit_channels::fixture();
    let _ = update(
        &mut shell,
        Message::Channel(channels::Action::Select(main_channel())),
    );
    let session = shell.edit_session_id.unwrap();
    shell.shape_form = shape_form();
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch);
    shell.selected_new_operator = Some(shape_candidate(None).token().operator_id().clone());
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
    let candidate = shape_candidate(None);
    let version = candidate.token().draft_version();
    let candidate = candidate.with_test_context(session, version);
    let generation = shell
        .shape_authoring
        .begin_extraction(
            session,
            4,
            ShapeExtractionSource::NewStage {
                channel_id: main_channel(),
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
    assert!(shell.shape_authoring.candidate().is_some());
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::SearchRoiX, "0.3".into()),
    );
    assert!(shell.shape_authoring.candidate().is_none());
    assert!(shell.workspace.candidate_expired);
    assert_eq!(shell.shape_form.maximum_rotation_deg, "9");
    assert!(shell.shape_authoring.new_stage_context().is_some());
    edit_channels::cleanup(shell).await;
}

pub async fn begin_new_shape_resets_stale_existing_values_once_to_production_defaults(
    launcher: &ScenarioLauncher,
) {
    let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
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

pub async fn cancel_new_shape_immediately_restores_selected_authoritative_form_and_provenance(
    launcher: &ScenarioLauncher,
) {
    let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
    let draft = draft_with_shape();
    let stage_id = draft.channels[0].stages[0].stage_id.clone();
    let expected =
        ShapeTemplateMatchForm::from_parameters(&draft.channels[0].stages[0].parameters).unwrap();
    let runtime = shell.started.as_mut().unwrap();
    let Screen::Edit(screen) = &mut runtime.snapshot.screen else {
        panic!()
    };
    screen.draft = draft.clone();
    shell
        .stage_selection
        .reconcile(&runtime.snapshot.screen, shell.edit_channel.as_ref());

    assert_eq!(
        update(&mut shell, Message::SelectStage(stage_id.clone())).units(),
        0
    );
    assert_eq!(shell.shape_form, expected);
    assert_eq!(shell.shape_display_name, "Original");
    let authoritative_provenance = shell.shape_form_provenance.clone();

    assert_eq!(
        update(
            &mut shell,
            Message::SelectNewOperator(
                crate::domain::id::OperatorId::new(
                    shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID,
                )
                .unwrap(),
            ),
        )
        .units(),
        0
    );
    assert_eq!(update(&mut shell, Message::AddSelectedOperator).units(), 0);
    assert_eq!(shell.shape_form, ShapeTemplateMatchForm::default());
    assert!(shell.shape_form_provenance.is_none());

    assert_eq!(update(&mut shell, Message::CancelNewStage).units(), 0);
    assert_eq!(shell.shape_form, expected);
    assert_eq!(shell.shape_display_name, "Original");
    assert_eq!(shell.shape_form_provenance, authoritative_provenance);
    assert!(shell.new_stage_editor.is_none());
    assert!(shell.selected_new_operator.is_none());
    assert!(shell.pending_insert_stage_id.is_none());
    assert!(matches!(shell.roi_selection, RoiSelection::Idle));
    assert!(!shell.shape_authoring.is_active());
    assert!(shell.shape_authoring.candidate().is_none());
    assert!(shell.modify_observation.is_none());

    shell.shape_form.maximum_rotation_deg = "local-unsaved".into();
    assert_eq!(
        update(&mut shell, Message::SelectStage(stage_id)).units(),
        0
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, "local-unsaved");

    shell.stage_selection.clear_selected();
    shell.selected_new_operator = Some(
        crate::domain::id::OperatorId::new(shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID)
            .unwrap(),
    );
    assert_eq!(update(&mut shell, Message::AddSelectedOperator).units(), 0);
    assert_eq!(update(&mut shell, Message::CancelNewStage).units(), 0);
    assert_eq!(shell.shape_form, ShapeTemplateMatchForm::default());
    assert!(shell.shape_form_provenance.is_none());

    cleanup_shell(shell, barrier).await;
}

pub async fn cancel_new_shape_candidate_preview_uses_the_same_immediate_authoritative_restore(
    launcher: &ScenarioLauncher,
) {
    let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
    let draft = draft_with_shape();
    let stage_id = draft.channels[0].stages[0].stage_id.clone();
    let expected =
        ShapeTemplateMatchForm::from_parameters(&draft.channels[0].stages[0].parameters).unwrap();
    let runtime = shell.started.as_mut().unwrap();
    let Screen::Edit(screen) = &mut runtime.snapshot.screen else {
        panic!()
    };
    screen.draft = draft;
    shell
        .stage_selection
        .reconcile(&runtime.snapshot.screen, shell.edit_channel.as_ref());
    let _ = update(&mut shell, Message::SelectStage(stage_id));
    let authoritative_provenance = shell.shape_form_provenance.clone();

    shell.selected_new_operator = Some(
        crate::domain::id::OperatorId::new(shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID)
            .unwrap(),
    );
    let _ = update(&mut shell, Message::AddSelectedOperator);
    let Screen::Edit(screen) = &shell.started.as_ref().unwrap().snapshot.screen else {
        panic!()
    };
    let mut candidate = shape_candidate(None);
    candidate = candidate.with_test_context(screen.mode_session_id, screen.draft.draft_version);
    let generation = shell
        .shape_authoring
        .begin_extraction(
            screen.mode_session_id,
            screen.draft.draft_version,
            ShapeExtractionSource::NewStage {
                channel_id: main_channel(),
                search_roi: candidate.search_roi,
                preprocessing: candidate.preprocessing,
            },
            false,
        )
        .unwrap();
    assert!(shell.shape_authoring.receive(generation, candidate));
    shell.pending_insert_stage_id = Some(StageId::new("pending_shape").unwrap());

    assert_eq!(update(&mut shell, Message::CancelNewStage).units(), 1);
    assert_eq!(shell.shape_form, expected);
    assert_eq!(shell.shape_display_name, "Original");
    assert_eq!(shell.shape_form_provenance, authoritative_provenance);
    assert!(!shell.shape_authoring.is_active());
    assert!(shell.shape_authoring.candidate().is_none());
    assert!(shell.pending_insert_stage_id.is_none());
    assert!(shell.modify_observation.is_none());

    cleanup_shell(shell, barrier).await;
}

pub async fn cancel_in_flight_new_shape_restores_authority_and_drops_late_success_and_failure(
    launcher: &ScenarioLauncher,
) {
    let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
    let draft = draft_with_shape();
    let stage_id = draft.channels[0].stages[0].stage_id.clone();
    let expected =
        ShapeTemplateMatchForm::from_parameters(&draft.channels[0].stages[0].parameters).unwrap();
    shell.previews.insert(
        main_channel(),
        frames::LivePreview::for_test(shape_candidate(None).source_frame),
    );
    let runtime = shell.started.as_mut().unwrap();
    let Screen::Edit(screen) = &mut runtime.snapshot.screen else {
        panic!()
    };
    screen.draft = draft;
    shell
        .stage_selection
        .reconcile(&runtime.snapshot.screen, shell.edit_channel.as_ref());
    let _ = update(&mut shell, Message::SelectStage(stage_id));
    let provenance = shell.shape_form_provenance.clone();

    for (generation, late_response) in [
        ExtractShapeTemplateResponse::Candidate({
            let mut candidate = shape_candidate(None);
            let Screen::Edit(screen) = &shell.started.as_ref().unwrap().snapshot.screen else {
                panic!()
            };
            candidate =
                candidate.with_test_context(screen.mode_session_id, screen.draft.draft_version);
            candidate
        }),
        ExtractShapeTemplateResponse::NoFrame,
    ]
    .into_iter()
    .enumerate()
    .map(|(cycle, response)| (1 + cycle as u64, response))
    {
        assert_eq!(
            update(
                &mut shell,
                Message::SelectNewOperator(
                    crate::domain::id::OperatorId::new(
                        shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID,
                    )
                    .unwrap(),
                ),
            )
            .units(),
            0
        );
        assert_eq!(update(&mut shell, Message::AddSelectedOperator).units(), 0);
        shell.shape_form = shape_form();
        let extraction = update(&mut shell, Message::ExtractNewShape);
        assert_eq!(extraction.units(), 1);
        shell.pending_insert_stage_id = Some(StageId::new("pending_shape").unwrap());

        assert_eq!(update(&mut shell, Message::CancelNewStage).units(), 0);
        assert!(shell.command_in_flight);
        assert!(shell.new_stage_editor.is_none());
        assert!(shell.selected_new_operator.is_none());
        assert!(shell.pending_insert_stage_id.is_none());
        assert!(matches!(shell.roi_selection, RoiSelection::Idle));
        assert!(!shell.shape_authoring.is_active());
        assert!(shell.shape_authoring.candidate().is_none());
        assert!(matches!(shell.color_extraction, ColorExtractionState::Idle));
        assert!(shell.modify_observation.is_none());
        assert_eq!(shell.shape_form, expected);
        assert_eq!(shell.shape_display_name, "Original");
        assert_eq!(shell.shape_form_provenance, provenance);

        let revocations = usize::from(matches!(
            late_response,
            ExtractShapeTemplateResponse::Candidate(_)
        ));
        assert_eq!(
            update(
                &mut shell,
                Message::ShapeExtracted(generation, late_response),
            )
            .units(),
            revocations
        );
        assert!(!shell.command_in_flight);
        assert!(!shell.shape_authoring.is_active());
        assert_eq!(shell.shape_form, expected);
        assert_eq!(shell.shape_display_name, "Original");
        assert_eq!(shell.shape_form_provenance, provenance);
    }

    cleanup_shell(shell, barrier).await;
}

#[test]
fn cancel_existing_shape_authoring_does_not_clear_new_stage_picker_state() {
    let session = ModeSessionIdGenerator::new().next();
    let stage_id = StageId::new("shape").unwrap();
    let mut shell = Shell {
        selected_new_operator: Some(
            crate::domain::id::OperatorId::new(form::COLOR_MEAN_MATCH_OPERATOR_ID).unwrap(),
        ),
        pending_insert_stage_id: Some(StageId::new("pending_shape").unwrap()),
        ..Shell::default()
    };
    let candidate = shape_candidate(Some(stage_id.clone()));
    let generation = shell
        .shape_authoring
        .begin_extraction(
            session,
            4,
            ShapeExtractionSource::ExistingStage {
                stage_id,
                search_roi: candidate.search_roi,
                preprocessing: candidate.preprocessing,
            },
            false,
        )
        .unwrap();

    assert_eq!(update(&mut shell, Message::CancelShapeAuthoring).units(), 0);
    assert!(!shell.shape_authoring.is_active());
    assert!(!shell.shape_authoring.receive(generation, candidate));
    assert!(shell.selected_new_operator.is_some());
    assert!(shell.pending_insert_stage_id.is_some());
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

    assert_eq!(
        update(
            &mut shell,
            Message::EditStageTolerancePercent(0, "50".into())
        )
        .units(),
        0
    );
    assert_eq!(
        shell.edit_form.as_ref().unwrap().stages[0]
            .parameters
            .as_ref()
            .unwrap()
            .tolerance_percent_state,
        TolerancePercentState::Mapped(50)
    );
    assert_eq!(
        update(&mut shell, Message::EditShapeTolerancePercent("0".into())).units(),
        0
    );
    assert_eq!(
        shell.shape_form.tolerance_percent_state,
        TolerancePercentState::Mapped(0)
    );
    assert!(shell.modify_observation.is_none());
}

#[test]
fn locked_tolerance_slider_and_input_messages_are_inert() {
    let mut shell = Shell {
        command_in_flight: true,
        insert_form: crate::gui::form::ColorMeanMatchForm::default(),
        shape_form: ShapeTemplateMatchForm::default(),
        ..Shell::default()
    };
    let color = shell.insert_form.clone();
    let shape = shell.shape_form.clone();
    for message in [
        Message::SetInsertTolerancePercent(0),
        Message::EditInsertTolerancePercent("100".into()),
        Message::SetShapeTolerancePercent(0),
        Message::EditShapeTolerancePercent("100".into()),
    ] {
        assert_eq!(update(&mut shell, message).units(), 0);
    }
    assert_eq!(shell.insert_form, color);
    assert_eq!(shell.shape_form, shape);
    assert!(shell.modify_observation.is_none());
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

pub async fn new_color_candidate_is_applied_only_to_the_insert_form(launcher: &ScenarioLauncher) {
    let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
    let Screen::Edit(screen) = &shell.started.as_ref().unwrap().snapshot.screen else {
        panic!("expected edit mode")
    };
    let stage_id =
        operator_editor::generate_stage_id_for(&screen.draft, form::COLOR_MEAN_MATCH_OPERATOR_ID);
    let mut extracted = candidate();
    extracted = extracted.with_test_context(
        screen.mode_session_id,
        screen.draft.draft_version,
        stage_id.clone(),
    );
    extracted.target_h_deg = 123.0;
    extracted.target_s = 0.45;
    extracted.target_v = 0.67;
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
    shell.selected_new_operator = Some(extracted.token().operator_id().clone());
    shell.insert_form.roi_x = "0.11".into();
    shell.insert_form.roi_y = "0.22".into();
    shell.insert_form.roi_width = "0.33".into();
    shell.insert_form.roi_height = "0.44".into();
    extracted.source_roi = shell.insert_form.roi().unwrap();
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
    assert!(shell.color_extraction.receive(extracted.clone()));

    let before_target = shell.insert_form.target_h_deg.clone();
    assert_eq!(update(&mut shell, Message::ConfirmColorTarget).units(), 1);
    assert_eq!(shell.insert_form.target_h_deg, before_target);
    assert!(shell.command_in_flight);
    assert!(shell.modify_observation.is_none());
    assert_eq!(
        update(&mut shell, Message::NewColorTargetConfirmed(Ok(extracted))).units(),
        0
    );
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
    candidate = candidate.with_test_context(session, 4);
    let source = ShapeExtractionSource::NewStage {
        channel_id: main_channel(),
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
    let channel = ChannelId::new("main").unwrap();
    let selection = RoiSelection::LocalPending {
        channel_id: channel.clone(),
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
        latest_accepted: None,
        presentation_source: None,
        presentation: None,
    };
    screen.draft.draft_version = 7;
    assert!(refresh::roi_selection_stale(
        &selection,
        Some(&ChannelId::new("other").unwrap()),
        &screen,
        None,
        Some((640, 480))
    ));
    assert!(!refresh::roi_selection_stale(
        &selection,
        Some(&channel),
        &screen,
        None,
        Some((640, 480))
    ));
    assert!(refresh::roi_selection_stale(
        &selection,
        Some(&channel),
        &screen,
        None,
        Some((800, 600))
    ));
    screen.draft.draft_version = 8;
    assert!(refresh::roi_selection_stale(
        &selection,
        Some(&channel),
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

#[test]
fn detailed_tolerance_field_edits_recompute_only_mapped_percent_state_locally() {
    use crate::gui::tolerance::TolerancePercentState;
    let mut shell = Shell::default();
    let color_target = crate::gui::tolerance::color_tolerance_from_percent(61).unwrap();
    let _ = update(
        &mut shell,
        Message::EditInsertField(ColorField::ToleranceHDeg, "bad".into()),
    );
    assert_eq!(
        shell.insert_form.tolerance_percent_state,
        TolerancePercentState::Custom
    );
    shell.insert_form.tolerance_s = color_target.s.to_string();
    shell.insert_form.tolerance_v = color_target.v.to_string();
    let _ = update(
        &mut shell,
        Message::EditInsertField(ColorField::ToleranceHDeg, color_target.h_deg.to_string()),
    );
    assert_eq!(
        shell.insert_form.tolerance_percent_state,
        TolerancePercentState::Mapped(61)
    );
    let _ = update(
        &mut shell,
        Message::EditInsertField(ColorField::TargetS, "0.3".into()),
    );
    assert_eq!(
        shell.insert_form.tolerance_percent_state,
        TolerancePercentState::Mapped(61)
    );

    let shape_target = crate::gui::tolerance::shape_tolerance_from_percent(62).unwrap();
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumMatchDistance, "bad".into()),
    );
    assert_eq!(
        shell.shape_form.tolerance_percent_state,
        TolerancePercentState::Custom
    );
    shell.shape_form.minimum_edge_coverage = shape_target.minimum_edge_coverage.to_string();
    shell.shape_form.maximum_missing_ratio = shape_target.maximum_missing_ratio.to_string();
    let _ = update(
        &mut shell,
        Message::EditShapeField(
            ShapeField::MaximumMatchDistance,
            shape_target.maximum_match_distance.to_string(),
        ),
    );
    assert_eq!(
        shell.shape_form.tolerance_percent_state,
        TolerancePercentState::Mapped(62)
    );
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "3".into()),
    );
    assert_eq!(
        shell.shape_form.tolerance_percent_state,
        TolerancePercentState::Mapped(62)
    );
    assert!(!shell.command_in_flight && shell.modify_observation.is_none());
}

#[test]
fn authoritative_shape_selection_rebuilds_form_across_sessions_without_touching_non_shape() {
    let mut draft = draft_with_shape();
    let sessions = crate::domain::id::ModeSessionIdGenerator::new();
    let expected =
        ShapeTemplateMatchForm::from_parameters(&draft.channels[0].stages[0].parameters).unwrap();
    let mut shell = Shell::default();
    shell.shape_form.maximum_rotation_deg = "stale".into();
    let mut screen = crate::app_controller::snapshot::EditScreenSnapshot {
        mode_session_id: sessions.next(),
        config_path: std::path::PathBuf::from("one.json"),
        draft: draft.clone(),
        latest_accepted: None,
        presentation_source: None,
        presentation: None,
    };
    shell
        .stage_selection
        .reconcile(&Screen::Edit(screen.clone()), Some(&main_channel()));
    refresh::sync_shape_form_from_snapshot(
        &mut shell.shape_form,
        &mut shell.shape_display_name,
        &mut shell.shape_form_provenance,
        shell.new_stage_editor,
        Some(&main_channel()),
        shell.stage_selection.selected(),
        &screen,
    );
    assert_eq!(shell.shape_form, expected);
    assert_eq!(shell.shape_display_name, "Original");
    shell.shape_form.maximum_rotation_deg = "local-unsaved".into();
    refresh::sync_shape_form_from_snapshot(
        &mut shell.shape_form,
        &mut shell.shape_display_name,
        &mut shell.shape_form_provenance,
        shell.new_stage_editor,
        Some(&main_channel()),
        shell.stage_selection.selected(),
        &screen,
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, "local-unsaved");

    let mut changed = shape_form();
    changed.maximum_rotation_deg = "7".into();
    draft.channels[0].stages[0].parameters =
        crate::builtin_operators::shape_template_match::authoring::edit_parameters(
            &draft.channels[0].stages[0].parameters,
            changed.authoring_values().unwrap(),
        )
        .unwrap();
    draft.channels[0].stages[0].display_name = "Second".into();
    draft.draft_version += 1;
    screen.draft = crate::gui::project_test_draft(draft);
    shell
        .stage_selection
        .reconcile(&Screen::Edit(screen.clone()), Some(&main_channel()));
    refresh::sync_shape_form_from_snapshot(
        &mut shell.shape_form,
        &mut shell.shape_display_name,
        &mut shell.shape_form_provenance,
        shell.new_stage_editor,
        Some(&main_channel()),
        shell.stage_selection.selected(),
        &screen,
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, "7");
    assert_eq!(shell.shape_display_name, "Second");
    shell.shape_form.maximum_rotation_deg = "old-session-local".into();
    screen.mode_session_id = sessions.next();
    refresh::sync_shape_form_from_snapshot(
        &mut shell.shape_form,
        &mut shell.shape_display_name,
        &mut shell.shape_form_provenance,
        shell.new_stage_editor,
        Some(&main_channel()),
        shell.stage_selection.selected(),
        &screen,
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, "7");
    let mut other_shape = screen.draft.channels[0].stages[0].clone();
    let other_id = StageId::new("other_shape").unwrap();
    other_shape.stage_id = other_id.clone();
    other_shape.display_name = "Third".into();
    screen.draft.channels[0].stages.push(other_shape);
    screen.draft = crate::gui::project_test_draft(screen.draft);
    shell
        .stage_selection
        .reconcile(&Screen::Edit(screen.clone()), Some(&main_channel()));
    shell.stage_selection.select(other_id);
    refresh::sync_shape_form_from_snapshot(
        &mut shell.shape_form,
        &mut shell.shape_display_name,
        &mut shell.shape_form_provenance,
        shell.new_stage_editor,
        Some(&main_channel()),
        shell.stage_selection.selected(),
        &screen,
    );
    assert_eq!(shell.shape_display_name, "Third");

    screen.draft.channels[0].stages[1].operator_id =
        crate::domain::id::OperatorId::new("color_mean_match").unwrap();
    screen
        .draft
        .editors
        .remove(&screen.draft.channels[0].stages[1].stage_id);
    shell.shape_form.maximum_rotation_deg = "do-not-submit".into();
    refresh::sync_shape_form_from_snapshot(
        &mut shell.shape_form,
        &mut shell.shape_display_name,
        &mut shell.shape_form_provenance,
        shell.new_stage_editor,
        Some(&main_channel()),
        shell.stage_selection.selected(),
        &screen,
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, "do-not-submit");
    assert_eq!(
        update(&mut shell, Message::SubmitShapeParameters).units(),
        0
    );
    assert!(shell.modify_observation.is_none());
}

#[test]
fn color_insert_response_and_snapshot_orders_select_only_authoritative_stage_id() {
    for response_first in [true, false] {
        let mut draft = draft_with_shape();
        let mut inserted_stage = draft.channels[0].stages[0].clone();
        let inserted = StageId::new("inserted_color").unwrap();
        inserted_stage.stage_id = inserted.clone();
        draft.channels[0].stages.push(inserted_stage);
        let mut shell = Shell {
            edit_form: Some(EditFormState::from_snapshot(&draft, Some(&main_channel()))),
            pending_insert_stage_id: Some(inserted.clone()),
            selected_new_operator: Some(
                crate::domain::id::OperatorId::new("color_mean_match").unwrap(),
            ),
            new_stage_editor: Some(operator_editor::OperatorEditorKind::ColorMeanMatch),
            ..Shell::default()
        };
        shell.stage_selection.reconcile(
            &Screen::Edit(crate::app_controller::snapshot::EditScreenSnapshot {
                mode_session_id: crate::domain::id::ModeSessionIdGenerator::new().next(),
                config_path: std::path::PathBuf::from("draft.json"),
                draft: draft.clone(),
                latest_accepted: None,
                presentation_source: None,
                presentation: None,
            }),
            Some(&main_channel()),
        );
        let mut observation = ModifyObservation::start();
        if response_first {
            assert_eq!(
                observation.observe_response(&ModifyDraftResponse::DraftModified(4)),
                ModifyOutcome::PendingOrComplete(false)
            );
            assert_eq!(shell.pending_insert_stage_id.as_ref(), Some(&inserted));
            observation.observe_snapshot(4);
        } else {
            observation.observe_snapshot(4);
            assert_eq!(shell.pending_insert_stage_id.as_ref(), Some(&inserted));
            assert_eq!(
                observation.observe_response(&ModifyDraftResponse::DraftModified(4)),
                ModifyOutcome::PendingOrComplete(true)
            );
        }
        assert!(observation.is_complete());
        update::complete_pending_insert(&mut shell);
        assert_eq!(shell.stage_selection.selected(), Some(&inserted));
        assert!(shell.pending_insert_stage_id.is_none());
    }
}

#[test]
fn modify_failure_keeps_pending_new_stage_state_for_explicit_retry() {
    let pending = StageId::new("pending_shape").unwrap();
    let mut shell = Shell {
        pending_insert_stage_id: Some(pending.clone()),
        selected_new_operator: Some(
            crate::domain::id::OperatorId::new("shape_template_match").unwrap(),
        ),
        new_stage_editor: Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch),
        ..Shell::default()
    };
    let mut observation = ModifyObservation::start();
    assert!(matches!(
        observation.observe_response(&ModifyDraftResponse::DraftVersionConflict {
            expected: 4,
            actual: 5,
        }),
        ModifyOutcome::Failed(_)
    ));
    assert_eq!(shell.pending_insert_stage_id.as_ref(), Some(&pending));
    assert!(shell.selected_new_operator.is_some());
    assert_eq!(
        shell.new_stage_editor,
        Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch)
    );
    assert_eq!(update(&mut shell, Message::CancelNewStage).units(), 0);
    assert!(shell.pending_insert_stage_id.is_none());
    assert!(shell.selected_new_operator.is_none());
    assert!(shell.new_stage_editor.is_none());
}
