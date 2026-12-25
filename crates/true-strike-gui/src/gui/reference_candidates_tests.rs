use super::*;
use crate::gui::expression::{LiteralKind, StageOutputRefForm};
use crate::{
    app_controller::snapshot::DraftConfigSnapshot,
    domain::id::{DecisionFieldId, OperatorId, SchemeId, StageId},
    scheme::{DecisionRule, OperatorEditorDecisionField, OperatorEditorEntry, ParameterValue},
};

fn snapshot(stages: Vec<crate::scheme::StageConfig>) -> DraftConfigSnapshot {
    DraftConfigSnapshot {
        draft_content_id: Default::default(),
        editors: Default::default(),
        draft_version: 1,
        scheme_id: SchemeId::new("scheme").unwrap(),
        revision: 1,
        name: "Draft".into(),
        channels: crate::gui::test_channels(stages),
        decision_rule: DecisionRule::AlwaysPass,
    }
}

fn stage(id: &str, name: &str, operator: &str, enabled: bool) -> crate::scheme::StageConfig {
    crate::scheme::StageConfig {
        stage_id: StageId::new(id).unwrap(),
        display_name: name.into(),
        operator_id: OperatorId::new(operator).unwrap(),
        enabled,
        parameters: ParameterValue::Null,
    }
}

type TestOperator = (
    &'static str,
    &'static str,
    Vec<(&'static str, ExpressionType)>,
);

fn catalog_with_operators(operators: Vec<TestOperator>) -> OperatorEditorCatalog {
    OperatorEditorCatalog::from_entries_for_test(
        operators
            .into_iter()
            .map(|(operator_id, display_name, fields)| OperatorEditorEntry {
                operator_id: OperatorId::new(operator_id).unwrap(),
                display_name: display_name.into(),
                editor_capability: None,
                authoring_capability: None,
                decision_fields: fields
                    .into_iter()
                    .map(|(field_id, value_type)| OperatorEditorDecisionField {
                        field_id: DecisionFieldId::new(field_id).unwrap(),
                        value_type,
                    })
                    .collect(),
            })
            .collect(),
    )
}

fn catalog_with_fields(fields: Vec<(&'static str, ExpressionType)>) -> OperatorEditorCatalog {
    catalog_with_operators(vec![("color_mean_match", "Color match", fields)])
}

fn formal_catalog() -> OperatorEditorCatalog {
    OperatorEditorCatalog::from_registry(&crate::scheme::OperatorRegistry::formal(
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    ))
}

#[test]
fn enabled_stages_are_candidates_and_disabled_stages_are_not() {
    let catalog = formal_catalog();
    let result = reference_candidates(
        &snapshot(vec![
            stage("first", "First", "color_mean_match", true),
            stage("disabled", "Disabled", "color_mean_match", false),
        ]),
        &catalog,
    )
    .unwrap();
    assert!(
        result
            .iter()
            .all(|candidate| candidate.stage_id.as_str() == "first")
    );
}

#[test]
fn workpiece_references_keep_channel_origin_and_typed_ids_across_reorder_and_removal() {
    use crate::domain::id::ChannelId;
    use crate::gui::expression::DecisionRuleForm;
    let catalog = catalog_with_fields(vec![
        ("value", ExpressionType::Float64),
        ("ok", ExpressionType::Bool),
    ]);
    let mut draft = snapshot(vec![stage("front", "Same", "color_mean_match", true)]);
    draft.channels.push(crate::scheme::ChannelConfig {
        channel_id: ChannelId::new("back").unwrap(),
        display_name: "Main".into(),
        stages: vec![stage("rear", "Same", "color_mean_match", true)],
    });
    let reference = |id: &str| ExpressionNodeForm::StageOutputRef {
        reference: StageOutputRefForm {
            pending_channel_id: None,
            stage_id: Some(StageId::new(id).unwrap()),
            field_id: Some(DecisionFieldId::new("ok").unwrap()),
        },
    };
    let root = ExpressionNodeForm::And(vec![reference("front"), reference("rear")]);
    let form = DecisionRuleForm::Expression(root.clone());
    draft.decision_rule = form.build().unwrap();
    let candidates = reference_candidates_for_expression(&draft, &catalog, &root, &[0]).unwrap();
    assert_eq!(
        candidates
            .iter()
            .map(|c| (
                c.channel_id.as_str(),
                c.stage_id.as_str(),
                c.field_id.as_str()
            ))
            .collect::<Vec<_>>(),
        [("main", "front", "ok"), ("back", "rear", "ok")]
    );
    draft.channels.reverse();
    let reordered = reference_candidates_for_expression(&draft, &catalog, &root, &[0]).unwrap();
    assert_eq!(reordered, candidates.into_iter().rev().collect::<Vec<_>>());
    assert_eq!(DecisionRuleForm::from_rule(&draft.decision_rule), form);
    draft.channels.remove(0);
    assert_eq!(DecisionRuleForm::from_rule(&draft.decision_rule), form);
    assert!(matches!(
        reference_status(
            &draft,
            &catalog,
            Some(&StageId::new("rear").unwrap()),
            Some(&DecisionFieldId::new("ok").unwrap())
        ),
        ReferenceStatus::StageMissing { .. }
    ));
}

#[test]
fn candidates_allow_a_later_enabled_stage_and_preserve_order() {
    let catalog = catalog_with_operators(vec![
        (
            "first_operator",
            "Same",
            vec![
                ("first_bool", ExpressionType::Bool),
                ("first_int", ExpressionType::Int64),
            ],
        ),
        (
            "later_operator",
            "Same",
            vec![
                ("later_float", ExpressionType::Float64),
                ("later_string", ExpressionType::String),
            ],
        ),
    ]);
    let result = reference_candidates(
        &snapshot(vec![
            stage("first", "Same", "first_operator", true),
            stage("later", "Same", "later_operator", true),
        ]),
        &catalog,
    )
    .unwrap();
    let actual: Vec<_> = result
        .iter()
        .map(|candidate| {
            (
                candidate.stage_id.as_str(),
                candidate.field_id.as_str(),
                candidate.value_type,
            )
        })
        .collect();
    assert_eq!(
        actual,
        vec![
            ("first", "first_bool", ExpressionType::Bool),
            ("first", "first_int", ExpressionType::Int64),
            ("later", "later_float", ExpressionType::Float64),
            ("later", "later_string", ExpressionType::String),
        ]
    );
    assert!(result[0].display_label().contains("first"));
    assert!(result[2].display_label().contains("later"));
    assert!(!result[0].display_label().contains("later"));
    assert!(!result[2].display_label().contains("first"));
}

#[test]
fn formal_color_and_shape_fields_are_complete_and_exactly_type_filtered() {
    let catalog = formal_catalog();
    let candidates = reference_candidates(
        &snapshot(vec![
            stage("color", "Color", "color_mean_match", true),
            stage("shape", "Shape", "shape_template_match", true),
        ]),
        &catalog,
    )
    .unwrap();
    let actual = candidates
        .iter()
        .map(|candidate| {
            (
                candidate.stage_id.as_str(),
                candidate.field_id.as_str(),
                candidate.value_type,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        vec![
            ("color", "matched", ExpressionType::Bool),
            ("color", "mean_h_deg", ExpressionType::Float64),
            ("color", "mean_s", ExpressionType::Float64),
            ("color", "mean_v", ExpressionType::Float64),
            ("color", "delta_h_deg", ExpressionType::Float64),
            ("color", "delta_s", ExpressionType::Float64),
            ("color", "delta_v", ExpressionType::Float64),
            ("shape", "matched", ExpressionType::Bool),
            ("shape", "score", ExpressionType::Float64),
            ("shape", "edge_coverage", ExpressionType::Float64),
            ("shape", "missing_ratio", ExpressionType::Float64),
        ]
    );

    let equality = ExpressionNodeForm::Compare {
        operator: crate::scheme::ComparisonOperator::Eq,
        left: Box::new(ExpressionNodeForm::Literal {
            kind: LiteralKind::Bool,
            value: "true".into(),
        }),
        right: Box::default(),
    };
    let bool_candidates = filter_reference_candidates(&equality, &[1], &candidates).unwrap();
    assert_eq!(
        bool_candidates
            .iter()
            .map(|candidate| (candidate.stage_id.as_str(), candidate.field_id.as_str()))
            .collect::<Vec<_>>(),
        vec![("color", "matched"), ("shape", "matched")]
    );

    let ordering = ExpressionNodeForm::Compare {
        operator: crate::scheme::ComparisonOperator::Lt,
        left: Box::default(),
        right: Box::new(ExpressionNodeForm::Literal {
            kind: LiteralKind::Float64,
            value: "0.5".into(),
        }),
    };
    let float_candidates = filter_reference_candidates(&ordering, &[0], &candidates).unwrap();
    assert_eq!(float_candidates.len(), 9);
    assert!(
        float_candidates
            .iter()
            .all(|candidate| candidate.value_type == ExpressionType::Float64)
    );
}

#[test]
fn empty_candidate_reasons_distinguish_no_enabled_and_no_fields() {
    let empty = OperatorEditorCatalog::from_registry(&crate::scheme::OperatorRegistry::new(
        vec![],
        std::time::Duration::from_secs(1),
    ));
    let error = reference_candidates(&snapshot(vec![]), &empty).unwrap_err();
    assert_eq!(
        error.empty_reason(),
        Some(ReferenceCandidateEmptyReason::NoEnabledStage)
    );
    let error = reference_candidates(
        &snapshot(vec![stage("disabled", "Disabled", "missing", false)]),
        &empty,
    )
    .unwrap_err();
    assert_eq!(error, ReferenceCandidateError::NoEnabledStage);
}

#[test]
fn enabled_stage_without_decision_fields_has_a_distinct_empty_reason() {
    let catalog = catalog_with_fields(vec![]);
    let error = reference_candidates(
        &snapshot(vec![stage("empty", "Empty", "color_mean_match", true)]),
        &catalog,
    )
    .unwrap_err();
    assert_eq!(error, ReferenceCandidateError::NoDecisionField);
    assert_eq!(
        error.empty_reason(),
        Some(ReferenceCandidateEmptyReason::NoDecisionField)
    );
}

#[test]
fn malformed_catalog_is_reported_instead_of_using_a_substitute_field() {
    let catalog = catalog_with_fields(vec![
        ("matched", ExpressionType::Bool),
        ("matched", ExpressionType::Int64),
    ]);
    let snapshot_value = snapshot(vec![stage(
        "inconsistent",
        "Inconsistent",
        "color_mean_match",
        true,
    )]);
    let error = reference_candidates(&snapshot_value, &catalog).unwrap_err();
    assert!(matches!(
        error,
        ReferenceCandidateError::CatalogInconsistent { .. }
    ));
    assert!(matches!(
        reference_status(
            &snapshot(vec![stage(
                "inconsistent",
                "Inconsistent",
                "color_mean_match",
                true,
            )]),
            &catalog,
            Some(&StageId::new("inconsistent").unwrap()),
            Some(&DecisionFieldId::new("matched").unwrap()),
        ),
        ReferenceStatus::CatalogInconsistent { .. }
    ));
}

#[test]
fn missing_operator_is_explicit_and_never_skipped() {
    let error = reference_candidates(
        &snapshot(vec![stage("unknown", "Unknown", "not_registered", true)]),
        &formal_catalog(),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        ReferenceCandidateError::MissingOperator { .. }
    ));
}

#[test]
fn statuses_preserve_original_ids_and_never_auto_select() {
    let catalog = formal_catalog();
    let stage_id = StageId::new("removed").unwrap();
    let field_id = DecisionFieldId::new("matched").unwrap();
    assert!(matches!(
        reference_status(&snapshot(vec![]), &catalog, Some(&stage_id), Some(&field_id)),
        ReferenceStatus::StageMissing { stage_id: id, field_id: Some(actual) }
            if id == stage_id && actual == field_id
    ));
    assert!(matches!(
        reference_status(
            &snapshot(vec![stage(
                "disabled",
                "Disabled",
                "color_mean_match",
                false
            )]),
            &catalog,
            Some(&StageId::new("disabled").unwrap()),
            Some(&field_id),
        ),
        ReferenceStatus::StageDisabled { .. }
    ));
    assert!(matches!(
        reference_status(
            &snapshot(vec![stage("present", "Present", "color_mean_match", true)]),
            &catalog,
            Some(&StageId::new("present").unwrap()),
            Some(&DecisionFieldId::new("gone").unwrap()),
        ),
        ReferenceStatus::FieldMissing { .. }
    ));
    assert!(matches!(
        reference_status(&snapshot(vec![]), &catalog, None, Some(&field_id)),
        ReferenceStatus::StageUnselected { field_id: Some(actual) } if actual == field_id
    ));
}

#[test]
fn registered_operator_replacement_reports_field_missing_and_preserves_ids() {
    let catalog = catalog_with_operators(vec![
        (
            "original_operator",
            "Original",
            vec![("matched", ExpressionType::Bool)],
        ),
        (
            "replacement_operator",
            "Replacement",
            vec![("other", ExpressionType::Float64)],
        ),
    ]);
    let stage_id = StageId::new("present").unwrap();
    let field_id = DecisionFieldId::new("matched").unwrap();
    assert!(matches!(
        reference_status(
            &snapshot(vec![stage("present", "Present", "original_operator", true)]),
            &catalog,
            Some(&stage_id),
            Some(&field_id),
        ),
        ReferenceStatus::Valid { .. }
    ));
    assert!(matches!(
        reference_status(
            &snapshot(vec![stage("present", "Present", "replacement_operator", true)]),
            &catalog,
            Some(&stage_id),
            Some(&field_id),
        ),
        ReferenceStatus::FieldMissing { stage_id: actual_stage, field_id: actual_field }
            if actual_stage == stage_id && actual_field == field_id
    ));
}

#[test]
fn valid_and_field_unselected_statuses_are_explicit() {
    let catalog = catalog_with_fields(vec![("matched", ExpressionType::Bool)]);
    let stage_id = StageId::new("present").unwrap();
    let field_id = DecisionFieldId::new("matched").unwrap();
    assert!(matches!(
        reference_status(
            &snapshot(vec![stage("present", "Present", "color_mean_match", true)]),
            &catalog,
            Some(&stage_id),
            Some(&field_id),
        ),
        ReferenceStatus::Valid {
            candidate: ReferenceCandidate { .. }
        }
    ));
    assert!(matches!(
        reference_status(&snapshot(vec![]), &catalog, Some(&stage_id), None),
        ReferenceStatus::StageMissing { field_id: None, .. }
    ));
    assert_eq!(
        reference_status(
            &snapshot(vec![stage("present", "Present", "color_mean_match", true)]),
            &catalog,
            Some(&stage_id),
            None
        ),
        ReferenceStatus::FieldUnselected { stage_id }
    );
}

#[test]
fn incompatible_reference_keeps_ids_even_without_any_replacement() {
    let catalog = catalog_with_fields(vec![("score", ExpressionType::Float64)]);
    let draft = snapshot(vec![stage("mark", "Mark", "color_mean_match", true)]);
    let reference = StageOutputRefForm {
        pending_channel_id: None,
        stage_id: Some(StageId::new("mark").unwrap()),
        field_id: Some(DecisionFieldId::new("score").unwrap()),
    };
    let root = ExpressionNodeForm::Not(Box::new(ExpressionNodeForm::StageOutputRef {
        reference: reference.clone(),
    }));
    assert_eq!(
        reference_candidates_for_expression(&draft, &catalog, &root, &[0]),
        Err(ReferenceCandidateError::NoCompatibleField)
    );
    assert!(has_invalid_reference(&draft, &catalog, &root));
    let ReferenceStatus::TypeMismatch { candidate } =
        reference_status_at(&draft, &catalog, &root, &[0], &reference)
    else {
        panic!("expected incompatible reference")
    };
    assert_eq!(Some(candidate.stage_id), reference.stage_id);
    assert_eq!(Some(candidate.field_id), reference.field_id);
}

#[test]
fn expression_filter_matches_each_exact_type_and_preserves_order() {
    let candidates = vec![
        candidate("bool", ExpressionType::Bool),
        candidate("int", ExpressionType::Int64),
        candidate("float", ExpressionType::Float64),
        candidate("string", ExpressionType::String),
    ];
    for (kind, expected) in [
        (LiteralKind::Bool, ExpressionType::Bool),
        (LiteralKind::Int64, ExpressionType::Int64),
        (LiteralKind::Float64, ExpressionType::Float64),
        (LiteralKind::String, ExpressionType::String),
    ] {
        let expression = ExpressionNodeForm::Compare {
            operator: crate::scheme::ComparisonOperator::Eq,
            left: Box::new(ExpressionNodeForm::Literal {
                kind,
                value: "value".into(),
            }),
            right: Box::default(),
        };
        let filtered = filter_reference_candidates(&expression, &[1], &candidates).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].value_type, expected);
    }
    let any = ExpressionNodeForm::Compare {
        operator: crate::scheme::ComparisonOperator::Eq,
        left: Box::new(ExpressionNodeForm::StageOutputRef {
            reference: StageOutputRefForm {
                pending_channel_id: None,
                stage_id: Some(StageId::new("missing").unwrap()),
                field_id: Some(DecisionFieldId::new("field").unwrap()),
            },
        }),
        right: Box::default(),
    };
    let filtered = filter_reference_candidates(&any, &[1], &candidates).unwrap();
    assert_eq!(
        filtered
            .iter()
            .map(|candidate| candidate.field_id.as_str())
            .collect::<Vec<_>>(),
        vec!["bool", "int", "float", "string"]
    );
}

#[test]
fn incompatible_types_in_a_valid_context_return_no_compatible_field() {
    let candidates = vec![
        candidate("int", ExpressionType::Int64),
        candidate("float", ExpressionType::Float64),
    ];
    let expression = ExpressionNodeForm::Compare {
        operator: crate::scheme::ComparisonOperator::Eq,
        left: Box::new(ExpressionNodeForm::Literal {
            kind: LiteralKind::Bool,
            value: "true".into(),
        }),
        right: Box::default(),
    };
    assert_eq!(
        filter_reference_candidates(&expression, &[1], &candidates),
        Err(ReferenceCandidateError::NoCompatibleField)
    );
}

#[test]
fn numeric_filter_rejects_cross_numeric_types_and_reports_context_conflict() {
    let candidates = vec![
        candidate("bool", ExpressionType::Bool),
        candidate("int", ExpressionType::Int64),
        candidate("float", ExpressionType::Float64),
        candidate("string", ExpressionType::String),
    ];
    let ordering = |kind| ExpressionNodeForm::Compare {
        operator: crate::scheme::ComparisonOperator::Lt,
        left: Box::default(),
        right: Box::new(ExpressionNodeForm::Literal {
            kind,
            value: "value".into(),
        }),
    };
    let numeric =
        filter_reference_candidates(&ordering(LiteralKind::Int64), &[0], &candidates).unwrap();
    assert_eq!(numeric[0].value_type, ExpressionType::Int64);
    assert_eq!(numeric.len(), 1);
    assert_eq!(
        filter_reference_candidates(&ordering(LiteralKind::Bool), &[0], &candidates),
        Err(ReferenceCandidateError::ExpressionTypeConflict {
            value_type: ExpressionType::Bool
        })
    );
    assert_eq!(
        filter_reference_candidates(&ordering(LiteralKind::String), &[0], &candidates),
        Err(ReferenceCandidateError::ExpressionTypeConflict {
            value_type: ExpressionType::String
        })
    );
}

#[test]
fn typed_candidate_selection_rejects_wrong_stage_even_when_labels_match() {
    let candidates = vec![candidate("matched", ExpressionType::Bool)];
    let same_label_stage = StageId::new("other_stage").unwrap();
    let field_id = DecisionFieldId::new("matched").unwrap();
    assert!(reference_candidate_for_ids(&candidates, &same_label_stage, &field_id).is_none());
    let mut relabeled = candidates[0].clone();
    relabeled.stage_display_name = "Different display text".into();
    assert!(
        reference_candidate_for_ids(&[relabeled], &StageId::new("stage").unwrap(), &field_id)
            .is_some()
    );
}

fn candidate(field_id: &'static str, value_type: ExpressionType) -> ReferenceCandidate {
    ReferenceCandidate {
        channel_id: crate::gui::main_channel(),
        channel_display_name: "Main".into(),
        stage_id: StageId::new("stage").unwrap(),
        stage_display_name: "Stage".into(),
        operator_id: OperatorId::new("operator").unwrap(),
        field_id: DecisionFieldId::new(field_id).unwrap(),
        value_type,
    }
}
