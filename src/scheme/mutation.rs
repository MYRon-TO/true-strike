//! Pure, all-or-nothing draft mutation candidate construction.

use crate::domain::id::StageId;

use super::ExpressionType;
use super::error::{AppCommandError, ConfigLocation, DecisionRuleLocation, StageLocation};
use super::expression::{FieldCheck, check_expression_fields};
use super::model::{DecisionRule, DraftMutation, InspectionSchemeConfig, StageConfig};
use super::registry::{OperatorConfigRegistry, validate_parameters};

/// Applies one mutation to a cloned configuration and returns the complete candidate.
/// The input configuration is never modified.
pub fn apply_draft_mutation(
    config: &InspectionSchemeConfig,
    mutation: DraftMutation,
    registry: &impl OperatorConfigRegistry,
) -> Result<InspectionSchemeConfig, AppCommandError> {
    let mut candidate = config.clone();
    match mutation {
        DraftMutation::SetName(name) => {
            validate_name(&name)?;
            candidate.name = name;
        }
        DraftMutation::InsertStage {
            before_stage_id,
            stage,
        } => {
            let index = insertion_index(&candidate, before_stage_id.as_ref())?;
            validate_stage_id(&stage, index)?;
            if candidate
                .stages
                .iter()
                .any(|item| item.stage_id == stage.stage_id)
            {
                return Err(invalid(
                    ConfigLocation::stage(index, StageLocation::StageId)
                        .expect("stage index must fit u64"),
                    "stage.duplicate_id",
                    "stage id is already present in the draft",
                ));
            }
            validate_stage_definition(&stage, index, registry)?;
            candidate.stages.insert(index, stage);
        }
        DraftMutation::RemoveStage(stage_id) => {
            let index = stage_index(&candidate, &stage_id)?;
            candidate.stages.remove(index);
        }
        DraftMutation::MoveStage {
            stage_id,
            before_stage_id,
        } => {
            if before_stage_id.as_ref() == Some(&stage_id) {
                return Err(invalid(
                    ConfigLocation::Stages,
                    "stage.self_anchor",
                    "move anchor must not be the target stage",
                ));
            }
            let source = stage_index(&candidate, &stage_id)?;
            // Resolve the anchor before removing the target, then compensate for the removal.
            let anchor = insertion_index(&candidate, before_stage_id.as_ref())?;
            let stage = candidate.stages.remove(source);
            let destination = if source < anchor { anchor - 1 } else { anchor };
            candidate.stages.insert(destination, stage);
        }
        DraftMutation::SetStageEnabled { stage_id, enabled } => {
            let index = stage_index(&candidate, &stage_id)?;
            candidate.stages[index].enabled = enabled;
        }
        DraftMutation::ReplaceStageDefinition {
            stage_id,
            operator_id,
            parameters,
        } => {
            let index = stage_index(&candidate, &stage_id)?;
            let replacement = StageConfig {
                stage_id: candidate.stages[index].stage_id.clone(),
                operator_id,
                enabled: candidate.stages[index].enabled,
                parameters,
            };
            validate_stage_definition(&replacement, index, registry)?;
            candidate.stages[index] = replacement;
        }
        DraftMutation::ReplaceStageParameters {
            stage_id,
            parameters,
        } => {
            let index = stage_index(&candidate, &stage_id)?;
            let descriptor = registry
                .get(&candidate.stages[index].operator_id)
                .ok_or_else(|| {
                    invalid(
                        ConfigLocation::stage(index, StageLocation::OperatorId)
                            .expect("stage index must fit u64"),
                        "operator.unknown",
                        "operator is not registered",
                    )
                })?;
            validate_parameter_value(index, descriptor, &parameters)?;
            candidate.stages[index].parameters = parameters;
        }
        DraftMutation::SetDecisionRule(decision_rule) => {
            validate_decision_rule(&decision_rule)?;
            candidate.decision_rule = decision_rule;
        }
    }
    Ok(candidate)
}

fn validate_name(name: &str) -> Result<(), AppCommandError> {
    let length = name.chars().count();
    if length == 0 {
        return Err(invalid(
            ConfigLocation::Name,
            "name.empty",
            "name must not be empty",
        ));
    }
    if length > 128 {
        return Err(invalid(
            ConfigLocation::Name,
            "name.too_long",
            "name exceeds 128 Unicode scalar values",
        ));
    }
    if name.chars().any(char::is_control)
        || name.chars().next().is_some_and(char::is_whitespace)
        || name.chars().next_back().is_some_and(char::is_whitespace)
    {
        return Err(invalid(
            ConfigLocation::Name,
            "name.invalid_character",
            "name contains a control character or leading/trailing whitespace",
        ));
    }
    Ok(())
}

fn stage_index(
    config: &InspectionSchemeConfig,
    stage_id: &StageId,
) -> Result<usize, AppCommandError> {
    config
        .stages
        .iter()
        .position(|stage| &stage.stage_id == stage_id)
        .ok_or_else(|| {
            invalid(
                ConfigLocation::Stages,
                "stage.not_found",
                "target stage was not found",
            )
        })
}

fn insertion_index(
    config: &InspectionSchemeConfig,
    before_stage_id: Option<&StageId>,
) -> Result<usize, AppCommandError> {
    match before_stage_id {
        None => Ok(config.stages.len()),
        Some(stage_id) => config
            .stages
            .iter()
            .position(|stage| &stage.stage_id == stage_id)
            .ok_or_else(|| {
                invalid(
                    ConfigLocation::Stages,
                    "stage.anchor_not_found",
                    "stage anchor was not found",
                )
            }),
    }
}

fn validate_stage_id(stage: &StageConfig, index: usize) -> Result<(), AppCommandError> {
    if stage.stage_id.is_valid() {
        Ok(())
    } else {
        Err(invalid(
            ConfigLocation::stage(index, StageLocation::StageId).expect("stage index must fit u64"),
            "stage.invalid_id",
            "stage id does not match [a-z][a-z0-9_]{0,63}",
        ))
    }
}

fn validate_stage_definition(
    stage: &StageConfig,
    index: usize,
    registry: &impl OperatorConfigRegistry,
) -> Result<(), AppCommandError> {
    let descriptor = registry.get(&stage.operator_id).ok_or_else(|| {
        invalid(
            ConfigLocation::stage(index, StageLocation::OperatorId)
                .expect("stage index must fit u64"),
            "operator.unknown",
            "operator is not registered",
        )
    })?;
    validate_parameter_value(index, descriptor, &stage.parameters)
}

fn validate_parameter_value(
    index: usize,
    descriptor: &super::registry::OperatorConfigDescriptor,
    parameters: &super::model::ParameterValue,
) -> Result<(), AppCommandError> {
    validate_parameters(
        &descriptor.operator_id,
        &descriptor.parameter_contract,
        parameters,
    )
    .map_err(|error| {
        invalid(
            ConfigLocation::stage(index, StageLocation::Parameters(error.path))
                .expect("stage index must fit u64"),
            error.code,
            error.diagnostic,
        )
    })
}

fn validate_decision_rule(rule: &DecisionRule) -> Result<(), AppCommandError> {
    let DecisionRule::Expression(expression) = rule else {
        return Ok(());
    };
    match check_expression_fields(expression) {
        Ok(FieldCheck::Complete(ExpressionType::Bool) | FieldCheck::PendingReferenceTypes) => {
            Ok(())
        }
        Ok(FieldCheck::Complete(_)) => Err(invalid(
            ConfigLocation::DecisionRule(DecisionRuleLocation::Expression(Default::default())),
            "decision_rule.root_type_mismatch",
            "expression root must have type Bool",
        )),
        Err(error) => Err(invalid(
            ConfigLocation::DecisionRule(DecisionRuleLocation::Expression(error.path)),
            error.code.as_str(),
            error.diagnostic,
        )),
    }
}

fn invalid(
    location: ConfigLocation,
    code: impl Into<String>,
    diagnostic: impl Into<String>,
) -> AppCommandError {
    AppCommandError::ConfigInvalid {
        location,
        code: code.into(),
        diagnostic: diagnostic.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::{DecisionFieldId, OperatorId, SchemeId};
    use crate::scheme::model::{Expression, ExpressionValue, ParameterValue};
    use crate::scheme::registry::{
        OperatorConfigDescriptor, ParameterContract, ParameterSchema, StageOutputType,
    };

    struct Registry(Vec<OperatorConfigDescriptor>);
    impl OperatorConfigRegistry for Registry {
        fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
            self.0.iter().find(|item| &item.operator_id == id)
        }
    }

    fn sid(value: &str) -> StageId {
        StageId::new(value).unwrap()
    }
    fn oid(value: &str) -> OperatorId {
        OperatorId::new(value).unwrap()
    }
    fn registry() -> Registry {
        Registry(vec![OperatorConfigDescriptor {
            operator_id: oid("bool_op"),
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Bool,
                validation_rules: vec![],
            },
            stage_output_type: StageOutputType("bool".into()),
            stage_output_fields: vec![],
            decision_fields: vec![],
        }])
    }
    fn stage(id: &str) -> StageConfig {
        StageConfig {
            stage_id: sid(id),
            operator_id: oid("bool_op"),
            enabled: true,
            parameters: ParameterValue::Bool(true),
        }
    }
    fn config() -> InspectionSchemeConfig {
        InspectionSchemeConfig {
            scheme_id: SchemeId::new("scheme").unwrap(),
            revision: 7,
            name: "Name".into(),
            stages: vec![stage("a"), stage("b")],
            decision_rule: DecisionRule::AlwaysPass,
        }
    }
    fn code(error: AppCommandError) -> String {
        let AppCommandError::ConfigInvalid { code, .. } = error else {
            panic!()
        };
        code
    }

    #[test]
    fn all_variants_build_candidates_without_changing_identity() {
        let registry = registry();
        let original = config();
        let named =
            apply_draft_mutation(&original, DraftMutation::SetName("New".into()), &registry)
                .unwrap();
        assert_eq!(named.name, "New");
        let inserted = apply_draft_mutation(
            &original,
            DraftMutation::InsertStage {
                before_stage_id: Some(sid("b")),
                stage: stage("c"),
            },
            &registry,
        )
        .unwrap();
        assert_eq!(
            inserted
                .stages
                .iter()
                .map(|s| s.stage_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "c", "b"]
        );
        let removed =
            apply_draft_mutation(&original, DraftMutation::RemoveStage(sid("a")), &registry)
                .unwrap();
        assert_eq!(removed.stages.len(), 1);
        let moved = apply_draft_mutation(
            &original,
            DraftMutation::MoveStage {
                stage_id: sid("a"),
                before_stage_id: None,
            },
            &registry,
        )
        .unwrap();
        assert_eq!(moved.stages[1].stage_id, sid("a"));
        let disabled = apply_draft_mutation(
            &original,
            DraftMutation::SetStageEnabled {
                stage_id: sid("a"),
                enabled: false,
            },
            &registry,
        )
        .unwrap();
        assert!(!disabled.stages[0].enabled);
        let defined = apply_draft_mutation(
            &original,
            DraftMutation::ReplaceStageDefinition {
                stage_id: sid("a"),
                operator_id: oid("bool_op"),
                parameters: ParameterValue::Bool(false),
            },
            &registry,
        )
        .unwrap();
        assert_eq!(defined.stages[0].stage_id, sid("a"));
        let parameters = apply_draft_mutation(
            &original,
            DraftMutation::ReplaceStageParameters {
                stage_id: sid("a"),
                parameters: ParameterValue::Bool(false),
            },
            &registry,
        )
        .unwrap();
        assert_eq!(parameters.stages[0].stage_id, sid("a"));
        let ruled = apply_draft_mutation(
            &original,
            DraftMutation::SetDecisionRule(DecisionRule::AlwaysFail),
            &registry,
        )
        .unwrap();
        assert_eq!(ruled.decision_rule, DecisionRule::AlwaysFail);
        for candidate in [
            named, inserted, removed, moved, disabled, defined, parameters, ruled,
        ] {
            assert_eq!(candidate.scheme_id, original.scheme_id);
            assert_eq!(candidate.revision, original.revision);
        }
        assert_eq!(original, config());
    }

    #[test]
    fn targets_anchors_duplicates_and_values_fail_structurally_and_leave_input_unchanged() {
        let registry = registry();
        let original = config();
        let cases = vec![
            DraftMutation::SetName(" bad".into()),
            DraftMutation::InsertStage {
                before_stage_id: Some(sid("missing")),
                stage: stage("c"),
            },
            DraftMutation::InsertStage {
                before_stage_id: None,
                stage: stage("a"),
            },
            DraftMutation::RemoveStage(sid("missing")),
            DraftMutation::MoveStage {
                stage_id: sid("missing"),
                before_stage_id: None,
            },
            DraftMutation::MoveStage {
                stage_id: sid("a"),
                before_stage_id: Some(sid("a")),
            },
            DraftMutation::SetStageEnabled {
                stage_id: sid("missing"),
                enabled: false,
            },
            DraftMutation::ReplaceStageDefinition {
                stage_id: sid("missing"),
                operator_id: oid("bool_op"),
                parameters: ParameterValue::Bool(true),
            },
            DraftMutation::ReplaceStageParameters {
                stage_id: sid("missing"),
                parameters: ParameterValue::Bool(true),
            },
            DraftMutation::SetDecisionRule(DecisionRule::Expression(Expression::Not(Box::new(
                Expression::Literal(ExpressionValue::Int64(1)),
            )))),
        ];
        for mutation in cases {
            assert!(apply_draft_mutation(&original, mutation, &registry).is_err());
            assert_eq!(original, config());
        }
        assert_eq!(
            code(
                apply_draft_mutation(&original, DraftMutation::SetName(String::new()), &registry)
                    .unwrap_err()
            ),
            "name.empty"
        );
        assert_eq!(
            code(
                apply_draft_mutation(
                    &original,
                    DraftMutation::ReplaceStageParameters {
                        stage_id: sid("a"),
                        parameters: ParameterValue::Int64(1)
                    },
                    &registry
                )
                .unwrap_err()
            ),
            "operator.bool_op.parameter.invalid_type"
        );
    }

    #[test]
    fn insert_rejects_invalid_id_before_duplicate_without_changing_input() {
        let registry = registry();
        let mut original = config();
        let invalid_id = StageId::from_unchecked_lexeme("Bad Id");
        original.stages.push(StageConfig {
            stage_id: invalid_id.clone(),
            operator_id: oid("bool_op"),
            enabled: true,
            parameters: ParameterValue::Bool(true),
        });
        let error = apply_draft_mutation(
            &original,
            DraftMutation::InsertStage {
                before_stage_id: Some(sid("b")),
                stage: StageConfig {
                    stage_id: invalid_id,
                    operator_id: oid("bool_op"),
                    enabled: true,
                    parameters: ParameterValue::Bool(true),
                },
            },
            &registry,
        )
        .unwrap_err();
        let AppCommandError::ConfigInvalid { location, code, .. } = error else {
            panic!("ConfigInvalid expected")
        };
        assert_eq!(code, "stage.invalid_id");
        assert_eq!(
            location,
            ConfigLocation::stage(1, StageLocation::StageId).unwrap()
        );
        assert_eq!(original.stages.len(), 3);
        assert_eq!(original.stages[2].stage_id.as_str(), "Bad Id");
    }

    #[test]
    fn reference_dependent_decision_rule_is_accepted_at_field_level() {
        let rule = DecisionRule::Expression(Expression::StageOutputRef {
            stage_id: sid("missing"),
            field_id: DecisionFieldId::new("result").unwrap(),
        });
        let candidate = apply_draft_mutation(
            &config(),
            DraftMutation::SetDecisionRule(rule.clone()),
            &registry(),
        )
        .unwrap();
        assert_eq!(candidate.decision_rule, rule);
        assert!(super::super::validation::validate_config(&candidate, &registry()).is_err());
    }
}
