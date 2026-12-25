use super::*;

#[tokio::test]
async fn shape_response_wiring_retains_fixed_source_frame_and_busy_state_blocks_edits() {
    let (mut shell, _sender) = edit_channels::fixture();
    let _ = update(
        &mut shell,
        Message::Channel(channels::Action::Select(main_channel())),
    );
    let candidate = shape_candidate(None).with_test_context(shell.edit_session_id.unwrap(), 4);
    let fixed = Arc::clone(&candidate.source_frame);
    shell.new_stage_editor = Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch);
    shell.selected_new_operator = Some(candidate.token().operator_id().clone());
    shell.shape_form = shape_form();
    assert!(
        shell
            .shape_authoring
            .begin_new_roi(candidate.token().mode_session_id(), 4, false)
    );
    let generation = shell
        .shape_authoring
        .begin_extraction(
            candidate.token().mode_session_id(),
            4,
            ShapeExtractionSource::NewStage {
                channel_id: main_channel(),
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
    use result_views::{Action, Category};
    assert_eq!(shell.feedback.category, Category::Test);
    assert!(shell.feedback.unread(Category::Extraction));
    let _ = update(
        &mut shell,
        Message::Feedback(Action::Select(Category::Extraction)),
    );
    let _ = update(
        &mut shell,
        Message::Feedback(Action::Details(Category::Extraction)),
    );
    let _ = result_views::feedback_view(&shell, workspace::screen(&shell).unwrap());
    assert!(!shell.feedback.unread(Category::Extraction));
    shell.command_in_flight = true;
    let old = shell.shape_form.maximum_rotation_deg.clone();
    let _ = update(
        &mut shell,
        Message::EditShapeField(ShapeField::MaximumRotation, "9".into()),
    );
    assert_eq!(shell.shape_form.maximum_rotation_deg, old);
    edit_channels::cleanup(shell).await;
}

#[test]
fn existing_shape_roi_interaction_updates_only_local_form_and_creates_no_mutation() {
    let mut shell = Shell::default();
    let changed = interaction::apply_local_roi(
        &mut shell,
        roi::LocalRoiSource::ExistingShape,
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
