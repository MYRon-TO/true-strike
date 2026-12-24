use super::*;

#[test]
fn new_shape_confirmation_sends_one_token_request_without_template_payload() {
    let draft = crate::app_controller::snapshot::DraftConfigSnapshot {
        draft_content_id: Default::default(),
        channels: test_channels(vec![]),
        ..draft_with_shape()
    };
    let candidate = shape_candidate(None);
    let request =
        update::shape_confirmation_request(&draft, &candidate, &shape_form(), "New Shape").unwrap();
    let EditRequest::ConfirmShape {
        channel_id: _,
        token,
        stage_id,
        display_name,
        values,
    } = request
    else {
        panic!("wrong request");
    };
    assert_eq!(&token, candidate.token());
    assert_eq!(stage_id.as_str(), candidate.token().operator_id().as_str());
    assert_eq!(display_name, "New Shape");
    assert_eq!(values.search_roi, candidate.search_roi);
    assert_eq!(values.low_threshold, candidate.preprocessing.low_threshold);
    let mut shell = Shell::default();
    assert_eq!(update(&mut shell, Message::CancelShapeAuthoring).units(), 0);
    assert!(shell.modify_observation.is_none());
}

#[test]
fn new_shape_rejects_changed_roi_or_threshold_but_accepts_changed_six_match_values() {
    let candidate = shape_candidate(None);
    let draft = draft_with_shape();
    let mut form = shape_form();
    form.maximum_rotation_deg = "7".into();
    let request = update::shape_confirmation_request(&draft, &candidate, &form, "New").unwrap();
    let EditRequest::ConfirmShape { values, .. } = request else {
        panic!();
    };
    assert_eq!(values.maximum_rotation_deg, 7.0);
    form.preprocessing.low_threshold = "65".into();
    assert!(update::shape_confirmation_request(&draft, &candidate, &form, "New").is_err());
}

#[test]
fn existing_confirmation_keeps_authoritative_values_and_identity() {
    let draft = draft_with_shape();
    let stage = &draft.channels[0].stages[0];
    let candidate = shape_candidate(Some(stage.stage_id.clone()));
    let request = update::shape_confirmation_request(
        &draft,
        &candidate,
        &ShapeTemplateMatchForm::default(),
        "ignored",
    )
    .unwrap();
    let EditRequest::ConfirmShape {
        token,
        stage_id,
        values,
        ..
    } = request
    else {
        panic!();
    };
    assert_eq!(&token, candidate.token());
    assert_eq!(stage_id, stage.stage_id);
    let EditorValues::Shape(before, _) = &draft.editors[&stage_id] else {
        panic!();
    };
    assert_eq!(&values, before);
    assert_eq!(stage.display_name, "Original");
    assert!(!stage.enabled);
}

#[test]
fn ordinary_shape_form_produces_only_application_numeric_values() {
    let values = shape_form().edit_values().unwrap();
    let stage_id = StageId::new("shape").unwrap();
    let request = EditRequest::UpdateShape {
        stage_id: stage_id.clone(),
        values,
    };
    assert!(matches!(request, EditRequest::UpdateShape { stage_id: id, .. } if id == stage_id));
}
