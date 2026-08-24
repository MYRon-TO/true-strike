//! Pure candidate generation and status classification for stage-output references.

use crate::{
    app_controller::snapshot::DraftConfigSnapshot,
    domain::id::{DecisionFieldId, OperatorId, StageId},
    scheme::{ExpressionType, OperatorEditorCatalog, OperatorEditorEntry},
};

/// A typed choice for a decision-expression stage-output reference.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceCandidate {
    pub stage_id: StageId,
    pub stage_display_name: String,
    pub operator_id: OperatorId,
    pub field_id: DecisionFieldId,
    pub value_type: ExpressionType,
}

impl ReferenceCandidate {
    /// Returns a label that remains unambiguous when stages share a display name.
    #[must_use]
    pub fn display_label(&self) -> String {
        format!("{} ({})", self.stage_display_name, self.stage_id.as_str())
    }
}

/// Reasons why a candidate query can legitimately have no choices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceCandidateEmptyReason {
    NoEnabledStage,
    NoDecisionField,
    NoCompatibleField,
}

/// Failure or empty-result reason while creating reference candidates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReferenceCandidateError {
    MissingOperator {
        stage_id: StageId,
        operator_id: OperatorId,
    },
    CatalogInconsistent {
        stage_id: StageId,
        operator_id: OperatorId,
    },
    NoEnabledStage,
    NoDecisionField,
    NoCompatibleField,
}

impl ReferenceCandidateError {
    #[must_use]
    pub fn empty_reason(&self) -> Option<ReferenceCandidateEmptyReason> {
        match self {
            Self::NoEnabledStage => Some(ReferenceCandidateEmptyReason::NoEnabledStage),
            Self::NoDecisionField => Some(ReferenceCandidateEmptyReason::NoDecisionField),
            Self::NoCompatibleField => Some(ReferenceCandidateEmptyReason::NoCompatibleField),
            Self::MissingOperator { .. } | Self::CatalogInconsistent { .. } => None,
        }
    }
}

/// The state of a typed reference in the current draft and editor catalog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReferenceStatus {
    StageUnselected {
        field_id: Option<DecisionFieldId>,
    },
    FieldUnselected {
        stage_id: StageId,
    },
    Valid {
        candidate: ReferenceCandidate,
    },
    StageMissing {
        stage_id: StageId,
        field_id: Option<DecisionFieldId>,
    },
    StageDisabled {
        stage_id: StageId,
        field_id: Option<DecisionFieldId>,
    },
    FieldMissing {
        stage_id: StageId,
        field_id: DecisionFieldId,
    },
    CatalogInconsistent {
        stage_id: StageId,
        field_id: Option<DecisionFieldId>,
    },
}

/// Generates choices in draft stage order and catalog field declaration order.
///
/// This function only reads the snapshot and immutable editor catalog. In particular, it does
/// not run configuration validation, build an inspection plan, or inspect stage output values.
#[must_use = "use the generated candidates or explicit error"]
pub fn reference_candidates(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
) -> Result<Vec<ReferenceCandidate>, ReferenceCandidateError> {
    generate_reference_candidates(snapshot, catalog)
}

/// See [`reference_candidates`].
#[must_use = "use the generated candidates or explicit error"]
pub fn generate_reference_candidates(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
) -> Result<Vec<ReferenceCandidate>, ReferenceCandidateError> {
    let mut candidates = Vec::new();
    let mut enabled_stage_count = 0;
    let mut enabled_stage_has_field = false;

    for stage in &snapshot.stages {
        if !stage.enabled {
            continue;
        }
        enabled_stage_count += 1;

        let Some(entry) = catalog.entry(&stage.operator_id) else {
            return Err(ReferenceCandidateError::MissingOperator {
                stage_id: stage.stage_id.clone(),
                operator_id: stage.operator_id.clone(),
            });
        };
        if !catalog_is_consistent(catalog) || !catalog_entry_is_consistent(entry) {
            return Err(ReferenceCandidateError::CatalogInconsistent {
                stage_id: stage.stage_id.clone(),
                operator_id: stage.operator_id.clone(),
            });
        }

        if !entry.decision_fields.is_empty() {
            enabled_stage_has_field = true;
        }
        candidates.extend(
            entry
                .decision_fields
                .iter()
                .map(|field| ReferenceCandidate {
                    stage_id: stage.stage_id.clone(),
                    stage_display_name: stage.display_name.clone(),
                    operator_id: stage.operator_id.clone(),
                    field_id: field.field_id.clone(),
                    value_type: field.value_type,
                }),
        );
    }

    if enabled_stage_count == 0 {
        return Err(ReferenceCandidateError::NoEnabledStage);
    }
    if !enabled_stage_has_field {
        return Err(ReferenceCandidateError::NoDecisionField);
    }
    Ok(candidates)
}

/// Classifies a form's optional typed IDs without repairing or selecting either ID.
#[must_use]
pub fn reference_status(
    snapshot: &DraftConfigSnapshot,
    catalog: &OperatorEditorCatalog,
    stage_id: Option<&StageId>,
    field_id: Option<&DecisionFieldId>,
) -> ReferenceStatus {
    let Some(stage_id) = stage_id else {
        return ReferenceStatus::StageUnselected {
            field_id: field_id.cloned(),
        };
    };
    let Some(field_id) = field_id else {
        return ReferenceStatus::FieldUnselected {
            stage_id: stage_id.clone(),
        };
    };

    let Some(stage) = snapshot
        .stages
        .iter()
        .find(|stage| &stage.stage_id == stage_id)
    else {
        return ReferenceStatus::StageMissing {
            stage_id: stage_id.clone(),
            field_id: Some(field_id.clone()),
        };
    };
    if !stage.enabled {
        return ReferenceStatus::StageDisabled {
            stage_id: stage_id.clone(),
            field_id: Some(field_id.clone()),
        };
    }

    let Some(entry) = catalog.entry(&stage.operator_id) else {
        return ReferenceStatus::CatalogInconsistent {
            stage_id: stage_id.clone(),
            field_id: Some(field_id.clone()),
        };
    };
    if !catalog_is_consistent(catalog) || !catalog_entry_is_consistent(entry) {
        return ReferenceStatus::CatalogInconsistent {
            stage_id: stage_id.clone(),
            field_id: Some(field_id.clone()),
        };
    }

    let Some(decision_field) = entry
        .decision_fields
        .iter()
        .find(|candidate| &candidate.field_id == field_id)
    else {
        return ReferenceStatus::FieldMissing {
            stage_id: stage_id.clone(),
            field_id: field_id.clone(),
        };
    };

    ReferenceStatus::Valid {
        candidate: ReferenceCandidate {
            stage_id: stage_id.clone(),
            stage_display_name: stage.display_name.clone(),
            operator_id: stage.operator_id.clone(),
            field_id: decision_field.field_id.clone(),
            value_type: decision_field.value_type,
        },
    }
}

fn catalog_is_consistent(catalog: &OperatorEditorCatalog) -> bool {
    catalog.entries().enumerate().all(|(index, entry)| {
        catalog_entry_is_consistent(entry)
            && !catalog
                .entries()
                .take(index)
                .any(|previous| previous.operator_id == entry.operator_id)
    })
}

fn catalog_entry_is_consistent(entry: &OperatorEditorEntry) -> bool {
    entry.operator_id.is_valid()
        && !entry.display_name.is_empty()
        && entry.display_name.chars().count() <= 128
        && !entry.display_name.chars().any(char::is_control)
        && entry
            .decision_fields
            .iter()
            .all(|field| field.field_id.is_valid())
        && entry
            .decision_fields
            .iter()
            .enumerate()
            .all(|(index, field)| {
                !entry.decision_fields[..index]
                    .iter()
                    .any(|previous| previous.field_id == field.field_id)
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app_controller::snapshot::DraftConfigSnapshot,
        domain::id::{DecisionFieldId, OperatorId, SchemeId, StageId},
        scheme::{DecisionRule, OperatorEditorDecisionField, OperatorEditorEntry, ParameterValue},
    };

    fn snapshot(stages: Vec<crate::scheme::StageConfig>) -> DraftConfigSnapshot {
        DraftConfigSnapshot {
            draft_version: 1,
            scheme_id: SchemeId::new("scheme").unwrap(),
            revision: 1,
            name: "Draft".into(),
            stages,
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
        OperatorEditorCatalog::from_registry(&crate::scheme::OperatorRegistry::formal())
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
        let error = reference_candidates(
            &snapshot(vec![stage(
                "inconsistent",
                "Inconsistent",
                "color_mean_match",
                true,
            )]),
            &catalog,
        )
        .unwrap_err();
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
        let catalog = formal_catalog();
        let error = reference_candidates(
            &snapshot(vec![stage("unknown", "Unknown", "not_registered", true)]),
            &catalog,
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
                &snapshot(vec![
                    stage("present", "Present", "original_operator", true,)
                ]),
                &catalog,
                Some(&stage_id),
                Some(&field_id),
            ),
            ReferenceStatus::Valid { .. }
        ));
        assert!(matches!(
            reference_status(
                &snapshot(vec![stage(
                    "present",
                    "Present",
                    "replacement_operator",
                    true,
                )]),
                &catalog,
                Some(&stage_id),
                Some(&field_id),
            ),
            ReferenceStatus::FieldMissing {
                stage_id: actual_stage,
                field_id: actual_field,
            } if actual_stage == stage_id && actual_field == field_id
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
        assert_eq!(
            reference_status(&snapshot(vec![]), &catalog, Some(&stage_id), None),
            ReferenceStatus::FieldUnselected { stage_id }
        );
    }
}
