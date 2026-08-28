#[test]
fn starting_camera_and_production_owned_display_fields_are_composed() {
    let starting = compose_camera_status(
        ApplicationLifecycle::Starting,
        CameraActorProjection::Capturing,
    );
    assert_eq!(starting, CameraStatus::Starting);

    let snapshot = compose_snapshot(
        ApplicationLifecycle::Running,
        Some(&production_state()),
        CameraActorProjection::Capturing,
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
    );
    let Screen::Production(screen) = snapshot.screen else {
        panic!("production screen expected");
    };
    assert_eq!(screen.config_path, PathBuf::from("scheme.json"));
    assert_eq!(screen.scheme_id.as_str(), "scheme");
    assert_eq!(screen.scheme_revision, 4);
    assert_eq!(screen.scheme_name, "Owned scheme");
    assert!(screen.presentation.is_none());
    assert!(screen.stages.is_empty());
}

#[test]
fn production_stage_projection_filters_preserves_order_roi_and_ownership() {
    let mut state = production_state_with_stages(vec![
        stage("first", true, "0.1"),
        stage("disabled", false, "0.2"),
        stage("last", true, "0.3"),
    ]);
    let snapshot = compose_snapshot(
        ApplicationLifecycle::Running,
        Some(&state),
        CameraActorProjection::Capturing,
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
    );
    let Screen::Production(screen) = snapshot.screen else {
        panic!("production screen expected");
    };
    assert_eq!(screen.stages.len(), 2);
    assert_eq!(screen.stages[0].stage_id.as_str(), "first");
    assert_eq!(screen.stages[0].display_name, "Stage first");
    assert_eq!(
        screen.stages[0].visualization,
        ProductionStageVisualization::ColorRoi(NormalizedRoi {
            x: 0.1,
            y: 0.0,
            width: 0.2,
            height: 0.3,
        })
    );
    assert!(screen.stages[0].enabled);
    assert_eq!(screen.stages[1].stage_id.as_str(), "last");
    assert!(matches!(
        screen.stages[1].visualization,
        ProductionStageVisualization::ColorRoi(NormalizedRoi { x: 0.3, .. })
    ));

    let AppState::ProductionMode(mode) = &mut state else {
        unreachable!()
    };
    mode.loaded_config.stages.clear();
    assert_eq!(screen.stages.len(), 2);
}

#[test]
fn non_color_stage_has_explicitly_no_visualization_and_does_not_parse_parameters() {
    let mut state = production_state_with_stages(vec![]);
    let AppState::ProductionMode(mode) = &mut state else {
        unreachable!()
    };
    mode.loaded_config.stages.push(StageConfig {
        stage_id: StageId::new("other").unwrap(),
        display_name: "Other visualization".into(),
        operator_id: OperatorId::new("registered_other").unwrap(),
        enabled: true,
        parameters: crate::scheme::ParameterValue::Bool(true),
    });

    let snapshot = compose_snapshot(
        ApplicationLifecycle::Running,
        Some(&state),
        CameraActorProjection::Capturing,
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
    );
    let Screen::Production(screen) = snapshot.screen else {
        panic!("production screen expected");
    };
    assert_eq!(screen.stages[0].display_name, "Other visualization");
    assert_eq!(
        screen.stages[0].visualization,
        ProductionStageVisualization::None
    );
}

#[test]
fn edit_snapshot_owns_stage_display_names_after_source_is_dropped() {
    let mut state = edit_state();
    let AppState::EditMode(mode) = &mut state else {
        unreachable!()
    };
    mode.draft_config
        .stages
        .push(stage("draft_stage", true, "0.1"));
    let snapshot = compose_snapshot(
        ApplicationLifecycle::Running,
        Some(&state),
        CameraActorProjection::Capturing,
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
    );
    drop(state);
    let Screen::Edit(screen) = snapshot.screen else {
        panic!("edit screen expected");
    };
    assert_eq!(screen.draft.stages[0].display_name, "Stage draft_stage");
}
