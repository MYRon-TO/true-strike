use super::*;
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
