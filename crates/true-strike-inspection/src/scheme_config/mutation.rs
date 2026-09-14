//! Pure, all-or-nothing draft mutation candidate construction.

use crate::domain::id::StageId;

use super::ExpressionType;
use super::descriptor::{OperatorConfigRegistry, validate_parameters};
use super::error::{AppCommandError, ConfigLocation, DecisionRuleLocation, StageLocation};
use super::expression::{FieldCheck, check_expression_fields};
use super::model::{DecisionRule, DraftMutation, InspectionSchemeConfig, StageConfig};
use super::validation::validate_stage_display_name;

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
        DraftMutation::SetStageDisplayName {
            stage_id,
            display_name,
        } => {
            let index = stage_index(&candidate, &stage_id)?;
            let location = ConfigLocation::stage(index, StageLocation::DisplayName)
                .expect("stage index must fit u64");
            validate_stage_display_name(&display_name, location)?;
            candidate.stages[index].display_name = display_name;
        }
        DraftMutation::ReplaceStageDefinition {
            stage_id,
            operator_id,
            parameters,
        } => {
            let index = stage_index(&candidate, &stage_id)?;
            let replacement = StageConfig {
                stage_id: candidate.stages[index].stage_id.clone(),
                display_name: candidate.stages[index].display_name.clone(),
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
    descriptor: &super::descriptor::OperatorConfigDescriptor,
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
#[path = "mutation_tests.rs"]
mod tests;
