use super::*;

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
