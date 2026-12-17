//! Pure, all-or-nothing draft mutation candidate construction.

use crate::domain::id::{ChannelId, StageId};

use super::ExpressionType;
use super::descriptor::{OperatorConfigRegistry, validate_parameters};
use super::error::{
    AppCommandError, ChannelLocation, ConfigLocation, DecisionRuleLocation, StageLocation,
};
use super::expression::{FieldCheck, check_expression_fields};
use super::model::{
    ChannelConfig, DecisionRule, DraftMutation, InspectionSchemeConfig, StageConfig,
};
use super::validation::{
    channel_location, validate_channel_display_name, validate_channel_identity, validate_name,
    validate_stage_display_name,
};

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
        DraftMutation::InsertChannel {
            channel_id,
            display_name,
            before_channel_id,
        } => {
            let index = channel_anchor(&candidate, before_channel_id.as_ref())?;
            validate_channel_identity(
                &channel_id,
                index,
                candidate
                    .channels
                    .iter()
                    .any(|c| c.channel_id == channel_id),
            )?;
            validate_channel_display_name(&display_name, index)?;
            candidate.channels.insert(
                index,
                ChannelConfig {
                    channel_id,
                    display_name,
                    stages: vec![],
                },
            );
        }
        DraftMutation::RemoveChannel(channel_id) => {
            let index = channel_index(&candidate, &channel_id)?;
            candidate.channels.remove(index);
        }
        DraftMutation::MoveChannel {
            channel_id,
            before_channel_id,
        } => {
            let index = channel_index(&candidate, &channel_id)?;
            let anchor = channel_anchor(&candidate, before_channel_id.as_ref())?;
            if index == anchor {
                return Err(invalid(
                    channel_location(index, ChannelLocation::Self_),
                    "channel.self_anchor",
                    "move anchor must not be the target channel",
                ));
            }
            let channel = candidate.channels.remove(index);
            candidate
                .channels
                .insert(anchor - usize::from(index < anchor), channel);
        }
        DraftMutation::SetChannelDisplayName {
            channel_id,
            display_name,
        } => {
            let index = channel_index(&candidate, &channel_id)?;
            validate_channel_display_name(&display_name, index)?;
            candidate.channels[index].display_name = display_name;
        }
        DraftMutation::InsertStage {
            channel_id,
            before_stage_id,
            stage,
        } => {
            let ci = channel_index(&candidate, &channel_id)?;
            let index = insertion_index(&candidate, ci, before_stage_id.as_ref())?;
            validate_stage_display_name(
                &stage.display_name,
                ConfigLocation::stage(ci, index, StageLocation::DisplayName)
                    .expect("stage index must fit u64"),
            )?;
            validate_stage_id(&stage, ci, index)?;
            if candidate
                .channels
                .iter()
                .flat_map(|channel| &channel.stages)
                .any(|item| item.stage_id == stage.stage_id)
            {
                return Err(invalid(
                    ConfigLocation::stage(ci, index, StageLocation::StageId)
                        .expect("stage index must fit u64"),
                    "stage.duplicate_id",
                    "stage id is already present in the draft",
                ));
            }
            validate_stage_definition(&stage, ci, index, registry)?;
            candidate.channels[ci].stages.insert(index, stage);
        }
        DraftMutation::RemoveStage(stage_id) => {
            let (ci, index) = stage_index(&candidate, &stage_id)?;
            candidate.channels[ci].stages.remove(index);
        }
        DraftMutation::MoveStage {
            stage_id,
            before_stage_id,
        } => {
            let (ci, index) = stage_index(&candidate, &stage_id)?;
            let anchor = insertion_index(&candidate, ci, before_stage_id.as_ref())?;
            if index == anchor {
                return Err(invalid(
                    ConfigLocation::stage(ci, index, StageLocation::Self_)
                        .expect("stage index must fit u64"),
                    "stage.self_anchor",
                    "move anchor must not be the target stage",
                ));
            }
            let stages = &mut candidate.channels[ci].stages;
            let stage = stages.remove(index);
            stages.insert(anchor - usize::from(index < anchor), stage);
        }
        DraftMutation::SetStageEnabled { stage_id, enabled } => {
            let (ci, index) = stage_index(&candidate, &stage_id)?;
            candidate.channels[ci].stages[index].enabled = enabled;
        }
        DraftMutation::SetStageDisplayName {
            stage_id,
            display_name,
        } => {
            let (ci, index) = stage_index(&candidate, &stage_id)?;
            let location = ConfigLocation::stage(ci, index, StageLocation::DisplayName)
                .expect("stage index must fit u64");
            validate_stage_display_name(&display_name, location)?;
            candidate.channels[ci].stages[index].display_name = display_name;
        }
        DraftMutation::ReplaceStageDefinition {
            stage_id,
            operator_id,
            parameters,
        } => {
            let (ci, index) = stage_index(&candidate, &stage_id)?;
            let replacement = StageConfig {
                stage_id: candidate.channels[ci].stages[index].stage_id.clone(),
                display_name: candidate.channels[ci].stages[index].display_name.clone(),
                operator_id,
                enabled: candidate.channels[ci].stages[index].enabled,
                parameters,
            };
            validate_stage_definition(&replacement, ci, index, registry)?;
            candidate.channels[ci].stages[index] = replacement;
        }
        DraftMutation::ReplaceStageParameters {
            stage_id,
            parameters,
        } => {
            let (ci, index) = stage_index(&candidate, &stage_id)?;
            let descriptor = registry
                .get(&candidate.channels[ci].stages[index].operator_id)
                .ok_or_else(|| {
                    invalid(
                        ConfigLocation::stage(ci, index, StageLocation::OperatorId)
                            .expect("stage index must fit u64"),
                        "operator.unknown",
                        "operator is not registered",
                    )
                })?;
            validate_parameter_value(ci, index, descriptor, &parameters)?;
            candidate.channels[ci].stages[index].parameters = parameters;
        }
        DraftMutation::SetDecisionRule(decision_rule) => {
            validate_decision_rule(&decision_rule)?;
            candidate.decision_rule = decision_rule;
        }
    }
    Ok(candidate)
}

fn channel_index(
    config: &InspectionSchemeConfig,
    id: &ChannelId,
) -> Result<usize, AppCommandError> {
    config
        .channels
        .iter()
        .position(|channel| &channel.channel_id == id)
        .ok_or_else(|| {
            invalid(
                ConfigLocation::Channels,
                "channel.not_found",
                "target channel was not found",
            )
        })
}
fn channel_anchor(
    config: &InspectionSchemeConfig,
    before: Option<&ChannelId>,
) -> Result<usize, AppCommandError> {
    let Some(id) = before else {
        return Ok(config.channels.len());
    };
    config
        .channels
        .iter()
        .position(|channel| &channel.channel_id == id)
        .ok_or_else(|| {
            invalid(
                ConfigLocation::Channels,
                "channel.anchor_not_found",
                "channel anchor was not found",
            )
        })
}
fn stage_index(
    config: &InspectionSchemeConfig,
    id: &StageId,
) -> Result<(usize, usize), AppCommandError> {
    config
        .channels
        .iter()
        .enumerate()
        .find_map(|(ci, channel)| {
            channel
                .stages
                .iter()
                .position(|stage| &stage.stage_id == id)
                .map(|index| (ci, index))
        })
        .ok_or_else(|| {
            invalid(
                ConfigLocation::Channels,
                "stage.not_found",
                "target stage was not found",
            )
        })
}
fn insertion_index(
    config: &InspectionSchemeConfig,
    ci: usize,
    before: Option<&StageId>,
) -> Result<usize, AppCommandError> {
    let stages = &config.channels[ci].stages;
    let Some(id) = before else {
        return Ok(stages.len());
    };
    stages
        .iter()
        .position(|stage| &stage.stage_id == id)
        .ok_or_else(|| {
            invalid(
                channel_location(ci, ChannelLocation::Stages),
                "stage.anchor_not_found",
                "stage anchor was not found in this channel",
            )
        })
}

fn validate_stage_id(stage: &StageConfig, ci: usize, index: usize) -> Result<(), AppCommandError> {
    if stage.stage_id.is_valid() {
        Ok(())
    } else {
        Err(invalid(
            ConfigLocation::stage(ci, index, StageLocation::StageId)
                .expect("stage index must fit u64"),
            "stage.invalid_id",
            "stage id does not match [a-z][a-z0-9_]{0,63}",
        ))
    }
}

fn validate_stage_definition(
    stage: &StageConfig,
    ci: usize,
    index: usize,
    registry: &impl OperatorConfigRegistry,
) -> Result<(), AppCommandError> {
    let descriptor = registry.get(&stage.operator_id).ok_or_else(|| {
        invalid(
            ConfigLocation::stage(ci, index, StageLocation::OperatorId)
                .expect("stage index must fit u64"),
            "operator.unknown",
            "operator is not registered",
        )
    })?;
    validate_parameter_value(ci, index, descriptor, &stage.parameters)
}

fn validate_parameter_value(
    ci: usize,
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
            ConfigLocation::stage(ci, index, StageLocation::Parameters(error.path))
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
