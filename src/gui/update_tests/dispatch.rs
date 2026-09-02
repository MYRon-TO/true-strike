use super::*;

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
    let _ =
        interaction::handle(&mut shell, Message::RoiPressed(iced::Point::new(0.2, 0.2))).unwrap();
    assert!(matches!(
        shell.roi_selection,
        RoiSelection::Dragging {
            ref stage_id,
            local_source: Some(roi::LocalRoiSource::NewShape { .. }),
            ..
        } if stage_id.as_str() == "shape_new_roi"
    ));
    cleanup_shell(shell, barrier).await;
}
