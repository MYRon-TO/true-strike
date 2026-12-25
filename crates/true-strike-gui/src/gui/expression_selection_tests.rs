use super::*;
use crate::domain::id::{DecisionFieldId, OperatorId, StageId};
use crate::gui::expression::StageOutputRefForm;
use crate::gui::reference_candidates::ReferenceCandidate;
use crate::scheme::ExpressionType;

fn reference(stage_id: Option<&str>, field_id: &str) -> StageOutputRefForm {
    StageOutputRefForm {
        pending_channel_id: None,
        stage_id: stage_id.map(|id| StageId::new(id).unwrap()),
        field_id: Some(DecisionFieldId::new(field_id).unwrap()),
    }
}

fn candidate(stage_id: &str, field_id: &str, value_type: ExpressionType) -> ReferenceCandidate {
    ReferenceCandidate {
        channel_id: crate::gui::main_channel(),
        channel_display_name: "Main".into(),
        stage_id: StageId::new(stage_id).unwrap(),
        stage_display_name: "Display name".into(),
        operator_id: OperatorId::new("operator").unwrap(),
        field_id: DecisionFieldId::new(field_id).unwrap(),
        value_type,
    }
}

#[test]
fn typed_field_selection_accepts_the_current_stage_and_filtered_type() {
    let mut form = reference(Some("old_stage"), "old_field");
    let candidates = vec![
        candidate("current_stage", "bool_field", ExpressionType::Bool),
        candidate("current_stage", "old_field", ExpressionType::Bool),
    ];
    choose_channel(&mut form, &candidates);
    assert_eq!(form.stage_id.as_ref().unwrap().as_str(), "current_stage");
    assert_eq!(form.pending_channel_id, None);
    assert_eq!(form.field_id, None);

    assert_eq!(
        select_field_from_candidates(
            &mut form,
            DecisionFieldId::new("bool_field").unwrap(),
            &candidates,
        ),
        Ok(())
    );
    assert_eq!(form.field_id.unwrap().as_str(), "bool_field");
}

#[test]
fn typed_field_selection_rejects_wrong_stage_without_changing_the_field() {
    let mut form = reference(Some("current_stage"), "old_field");
    let candidates = vec![candidate("other_stage", "bool_field", ExpressionType::Bool)];

    assert_eq!(
        select_field_from_candidates(
            &mut form,
            DecisionFieldId::new("bool_field").unwrap(),
            &candidates,
        ),
        Err(ExpressionFieldSelectionError::CandidateNotAvailable)
    );
    assert_eq!(form.field_id.unwrap().as_str(), "old_field");
}

#[test]
fn typed_field_selection_rejects_a_type_incompatible_field_without_changing_the_field() {
    let mut form = reference(Some("current_stage"), "old_field");
    // The candidate list is already filtered for the expression path, so this field is absent.
    let candidates = vec![candidate(
        "current_stage",
        "other_field",
        ExpressionType::Int64,
    )];

    assert_eq!(
        select_field_from_candidates(
            &mut form,
            DecisionFieldId::new("bool_field").unwrap(),
            &candidates,
        ),
        Err(ExpressionFieldSelectionError::CandidateNotAvailable)
    );
    assert_eq!(form.field_id.unwrap().as_str(), "old_field");
}

#[test]
fn typed_field_selection_rejects_an_unselected_stage_without_changing_the_field() {
    let mut form = reference(None, "old_field");
    let candidates = vec![candidate(
        "current_stage",
        "bool_field",
        ExpressionType::Bool,
    )];

    assert_eq!(
        select_field_from_candidates(
            &mut form,
            DecisionFieldId::new("bool_field").unwrap(),
            &candidates,
        ),
        Err(ExpressionFieldSelectionError::StageUnselected)
    );
    assert_eq!(form.field_id.unwrap().as_str(), "old_field");
}
