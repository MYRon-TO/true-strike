use super::*;

pub async fn confirm_shape_candidate_message_dispatches_exactly_one_mutation_task(
    launcher: &ScenarioLauncher,
) {
    let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
    let Screen::Edit(screen) = &shell.started.as_ref().unwrap().snapshot.screen else {
        panic!()
    };
    let (session, version) = (screen.mode_session_id, screen.draft.draft_version);
    let mut candidate = shape_candidate(None);
    candidate = candidate.with_test_context(session, version);
    assert!(shell.shape_authoring.begin_new_roi(session, version, false));
    let generation = shell
        .shape_authoring
        .begin_extraction(
            session,
            version,
            ShapeExtractionSource::NewStage {
                channel_id: main_channel(),
                search_roi: candidate.search_roi,
                preprocessing: candidate.preprocessing,
            },
            false,
        )
        .unwrap();
    assert!(shell.shape_authoring.receive(generation, candidate));
    shell.shape_form = shape_form();
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch);
    shell.selected_new_operator = Some(
        shell
            .shape_authoring
            .candidate()
            .unwrap()
            .token()
            .operator_id()
            .clone(),
    );
    let task = update(&mut shell, Message::ConfirmShapeCandidate);
    assert_eq!(task.units(), 1);
    assert!(matches!(
        shell.shape_authoring,
        ShapeAuthoringState::ApplyingInsert { .. }
    ));
    assert!(shell.modify_observation.is_some());
    cleanup_shell(shell, barrier).await;
}

pub async fn new_shape_insert_failure_allows_explicit_retry_and_view_cancel_clears_everything(
    launcher: &ScenarioLauncher,
) {
    let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
    let Screen::Edit(screen) = &shell.started.as_ref().unwrap().snapshot.screen else {
        panic!()
    };
    let (session, version) = (screen.mode_session_id, screen.draft.draft_version);
    let mut candidate = shape_candidate(None);
    candidate = candidate.with_test_context(session, version);
    assert!(shell.shape_authoring.begin_new_roi(session, version, false));
    let generation = shell
        .shape_authoring
        .begin_extraction(
            session,
            version,
            ShapeExtractionSource::NewStage {
                channel_id: main_channel(),
                search_roi: candidate.search_roi,
                preprocessing: candidate.preprocessing,
            },
            false,
        )
        .unwrap();
    assert!(shell.shape_authoring.receive(generation, candidate));
    shell.shape_form = shape_form();
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch);
    shell.selected_new_operator = Some(
        crate::domain::id::OperatorId::new(shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID)
            .unwrap(),
    );
    assert_eq!(
        update(&mut shell, Message::ConfirmShapeCandidate).units(),
        1
    );
    assert!(shell.pending_insert_stage_id.is_some());
    let failure = ModifyDraftResponse::DraftVersionConflict {
        expected: version,
        actual: version + 1,
    };
    assert_eq!(
        update(&mut shell, Message::Modified(failure.clone())).units(),
        0
    );
    assert!(shell.shape_authoring.candidate().is_none());
    assert!(shell.pending_insert_stage_id.is_none());
    assert_eq!(shell.shape_form, shape_form());
    assert_eq!(
        update(&mut shell, Message::ConfirmShapeCandidate).units(),
        0
    );
    assert!(shell.shape_authoring.new_stage_context().is_some());
    assert_eq!(update(&mut shell, Message::CancelNewStage).units(), 0);
    assert!(!shell.shape_authoring.is_active());
    assert!(shell.new_stage_editor.is_none());
    assert!(shell.selected_new_operator.is_none());
    assert!(shell.pending_insert_stage_id.is_none());
    assert!(matches!(shell.roi_selection, RoiSelection::Idle));
    assert!(shell.modify_observation.is_none());
    cleanup_shell(shell, barrier).await;
}

pub async fn color_insert_actual_modified_and_refresh_orders_select_authoritative_stage_id(
    launcher: &ScenarioLauncher,
) {
    for response_first in [true, false] {
        let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
        shell.insert_form.roi_x = "0.1".into();
        shell.insert_form.roi_y = "0.1".into();
        shell.insert_form.roi_width = "0.5".into();
        shell.insert_form.roi_height = "0.5".into();
        shell.insert_form.target_h_deg = "120".into();
        shell.insert_form.target_s = "0.5".into();
        shell.insert_form.target_v = "0.5".into();
        let inserted = StageId::new("actual_color_insert").unwrap();
        let mutation = DraftMutation::InsertStage {
            channel_id: main_channel(),
            before_stage_id: None,
            stage: crate::scheme::StageConfig {
                stage_id: inserted.clone(),
                display_name: "Actual Color".into(),
                operator_id: crate::domain::id::OperatorId::new("color_mean_match").unwrap(),
                enabled: true,
                parameters: shell.insert_form.parameters().unwrap(),
            },
        };
        let expected = shell.edit_form.as_ref().unwrap().source_version;
        let client = shell.started.as_ref().unwrap().client.clone();
        let response = client.modify_draft(expected, mutation).await;
        shell.command_in_flight = true;
        shell.modify_observation = Some(ModifyObservation::start());
        shell.pending_insert_stage_id = Some(inserted.clone());
        shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
        if response_first {
            let _ = update(&mut shell, Message::Modified(response));
            assert_ne!(shell.stage_selection.selected(), Some(&inserted));
            let _ = refresh::latest_values(&mut shell);
        } else {
            let _ = refresh::latest_values(&mut shell);
            assert_ne!(shell.stage_selection.selected(), Some(&inserted));
            let _ = update(&mut shell, Message::Modified(response));
        }
        assert_eq!(shell.stage_selection.selected(), Some(&inserted));
        assert!(shell.pending_insert_stage_id.is_none());
        cleanup_shell(shell, barrier).await;
    }
}

pub async fn existing_shape_roi_messages_dispatch_to_local_form_without_mutation(
    launcher: &ScenarioLauncher,
) {
    let (mut shell, _file, barrier) = dispatched_shell(launcher).await;
    shell.workspace.live = Some(main_channel());
    install_live_frame(&mut shell);
    let runtime = shell.started.as_mut().unwrap();
    let Screen::Edit(screen) = &mut runtime.snapshot.screen else {
        panic!()
    };
    screen.draft = draft_with_shape();
    shell.edit_form = Some(EditFormState::from_snapshot(
        &screen.draft,
        shell.edit_channel.as_ref(),
    ));
    let stage_id = screen.draft.channels[0].stages[0].stage_id.clone();
    let screen_snapshot = screen.clone();
    shell
        .stage_selection
        .reconcile(&runtime.snapshot.screen, shell.edit_channel.as_ref());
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
        interaction::handle(
            &mut shell,
            Message::RoiPressed(iced::Point::new(0.1, 0.2), iced::Rectangle::default())
        )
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
        RoiSelection::LocalPending { .. }
    ));
    assert_eq!(
        shell.roi_selection.temporary_rect(),
        preview_geometry::drag_rect(iced::Point::new(0.1, 0.2), iced::Point::new(0.5, 0.7))
    );
    let _ = update(&mut shell, Message::CancelShapeAuthoring);
    assert!(matches!(shell.roi_selection, RoiSelection::Idle));
    shell.selected_new_operator = Some(
        crate::domain::id::OperatorId::new(shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID)
            .unwrap(),
    );
    let _ = update(&mut shell, Message::AddSelectedOperator);
    let _ = interaction::handle(
        &mut shell,
        Message::RoiPressed(iced::Point::new(0.2, 0.2), iced::Rectangle::default()),
    )
    .unwrap();
    assert!(matches!(
        shell.roi_selection,
        RoiSelection::Dragging {
            ref stage_id,
            local_source: roi::LocalRoiSource::NewShape { .. },
            ..
        } if stage_id.as_str() == "shape_new_roi"
    ));
    cleanup_shell(shell, barrier).await;
}
