//! Deterministic workpiece and single-channel validation of in-memory scheme configuration.

use std::collections::{HashMap, HashSet};

use crate::domain::id::{ChannelId, DecisionFieldId, StageId};

use super::descriptor::{
    OperatorConfigDescriptor, OperatorConfigRegistry, ParameterSchema, validate_parameters,
};
use super::error::{
    AppCommandError, ChannelLocation, ConfigLocation, DecisionRuleLocation, ParameterPath,
    ParameterPathSegment, StageLocation,
};
use super::expression::{ExpressionTypeEnvironment, ReferenceTypeError, check_expression};
use super::model::{ChannelConfig, DecisionRule, InspectionSchemeConfig, ParameterValue};

pub fn validate_config(
    config: &InspectionSchemeConfig,
    registry: &impl OperatorConfigRegistry,
) -> Result<(), AppCommandError> {
    if !config.scheme_id.is_valid() {
        return invalid(
            ConfigLocation::SchemeId,
            "scheme.invalid_id",
            "scheme_id is not a valid identifier",
        );
    }
    if config.revision == 0 {
        return invalid(
            ConfigLocation::Revision,
            "revision.invalid",
            "revision must be at least one",
        );
    }
    validate_name(&config.name)?;
    if config.channels.is_empty() {
        return invalid(
            ConfigLocation::Channels,
            "channels.empty",
            "a workpiece requires at least one channel",
        );
    }
    validate_scope(config, None, registry)
}

/// Validate just the requested channel, including identity conflicts with other channels.
pub fn validate_channel<'a>(
    config: &'a InspectionSchemeConfig,
    channel_id: &ChannelId,
    registry: &impl OperatorConfigRegistry,
) -> Result<&'a ChannelConfig, AppCommandError> {
    let Some(index) = config
        .channels
        .iter()
        .position(|channel| &channel.channel_id == channel_id)
    else {
        return invalid(
            ConfigLocation::Channels,
            "channel.not_found",
            "target channel was not found",
        );
    };
    validate_scope(config, Some(index), registry)?;
    Ok(&config.channels[index])
}

fn validate_scope(
    config: &InspectionSchemeConfig,
    target: Option<usize>,
    registry: &impl OperatorConfigRegistry,
) -> Result<(), AppCommandError> {
    let channels = config
        .channels
        .iter()
        .enumerate()
        .filter(|(index, _)| target.is_none_or(|target| target == *index));
    let mut channel_ids = HashSet::new();
    let mut stage_ids = HashSet::new();
    // Other channels reserve identities but do not participate in local validation.
    if let Some(target) = target {
        for (index, channel) in config.channels.iter().enumerate() {
            if index != target {
                channel_ids.insert(&channel.channel_id);
                stage_ids.extend(channel.stages.iter().map(|stage| &stage.stage_id));
            }
        }
    }
    for (ci, channel) in channels.clone() {
        validate_channel_identity(
            &channel.channel_id,
            ci,
            !channel_ids.insert(&channel.channel_id),
        )?;
        validate_channel_display_name(&channel.display_name, ci)?;
        for (index, stage) in channel.stages.iter().enumerate() {
            validate_stage_display_name(
                &stage.display_name,
                stage_location(ci, index, StageLocation::DisplayName),
            )?;
        }
    }
    let stages = channels.clone().flat_map(|(ci, channel)| {
        channel
            .stages
            .iter()
            .enumerate()
            .map(move |(index, stage)| (ci, index, stage))
    });
    for (ci, index, stage) in stages.clone() {
        if !stage.stage_id.is_valid() {
            return invalid(
                stage_location(ci, index, StageLocation::StageId),
                "stage.invalid_id",
                "stage_id is not a valid identifier",
            );
        }
        if !stage_ids.insert(&stage.stage_id) {
            return invalid(
                stage_location(ci, index, StageLocation::StageId),
                "stage.duplicate_id",
                "stage_id is duplicated",
            );
        }
    }
    let mut descriptors = HashMap::new();
    for (ci, index, stage) in stages.clone() {
        let Some(descriptor) = registry
            .get(&stage.operator_id)
            .filter(|_| stage.operator_id.is_valid())
        else {
            return invalid(
                stage_location(ci, index, StageLocation::OperatorId),
                "operator.unknown",
                "operator is not registered",
            );
        };
        descriptors.insert(&stage.stage_id, (stage.enabled, descriptor));
    }
    for (ci, index, stage) in stages {
        let descriptor = descriptors[&stage.stage_id].1;
        if let Err(error) = validate_parameters(
            &stage.operator_id,
            &descriptor.parameter_contract,
            &stage.parameters,
        ) {
            return invalid(
                stage_location(ci, index, StageLocation::Parameters(error.path)),
                &error.code,
                &error.diagnostic,
            );
        }
    }
    for (ci, channel) in channels {
        for (index, stage) in channel.stages.iter().enumerate() {
            if stage.enabled {
                validate_references(
                    channel,
                    &descriptors,
                    (ci, index),
                    &descriptors[&stage.stage_id].1.parameter_contract.schema,
                    &stage.parameters,
                    ParameterPath::root(),
                )?;
            }
        }
    }
    if target.is_none()
        && let DecisionRule::Expression(expression) = &config.decision_rule
        && let Err(error) = check_expression(expression, &DecisionEnvironment { descriptors })
    {
        return invalid(
            ConfigLocation::DecisionRule(DecisionRuleLocation::Expression(error.path)),
            error.code.as_str(),
            &error.diagnostic,
        );
    }
    Ok(())
}

pub(super) fn validate_channel_identity(
    id: &ChannelId,
    index: usize,
    duplicate: bool,
) -> Result<(), AppCommandError> {
    let location = channel_location(index, ChannelLocation::ChannelId);
    if !id.is_valid() {
        return invalid(location, "channel.invalid_id", "invalid channel identifier");
    }
    if duplicate {
        return invalid(location, "channel.duplicate_id", "channel_id is duplicated");
    }
    Ok(())
}

pub(super) fn validate_channel_display_name(
    name: &str,
    index: usize,
) -> Result<(), AppCommandError> {
    validate_display_name(
        name,
        channel_location(index, ChannelLocation::DisplayName),
        "channel",
    )
}

pub(super) fn validate_name(name: &str) -> Result<(), AppCommandError> {
    let length = name.chars().count();
    if length == 0 {
        return invalid(ConfigLocation::Name, "name.empty", "name must not be empty");
    }
    if length > 128 {
        return invalid(
            ConfigLocation::Name,
            "name.too_long",
            "name exceeds 128 Unicode scalar values",
        );
    }
    if name.chars().any(char::is_control)
        || name.chars().next().is_some_and(char::is_whitespace)
        || name.chars().last().is_some_and(char::is_whitespace)
    {
        return invalid(
            ConfigLocation::Name,
            "name.invalid_character",
            "name contains a control character or leading/trailing whitespace",
        );
    }
    Ok(())
}

/// Validates a stage display name while preserving the caller's structural location.
pub fn validate_stage_display_name(
    display_name: &str,
    location: ConfigLocation,
) -> Result<(), AppCommandError> {
    validate_display_name(display_name, location, "stage")
}

fn validate_display_name(
    name: &str,
    location: ConfigLocation,
    kind: &str,
) -> Result<(), AppCommandError> {
    let (suffix, message) = if name.is_empty() {
        ("empty", "display name must not be empty")
    } else if name.chars().count() > 128 {
        ("too_long", "display name exceeds 128 Unicode scalar values")
    } else if name.chars().any(char::is_control) {
        (
            "invalid_character",
            "display name contains a control character",
        )
    } else {
        return Ok(());
    };
    invalid(location, &format!("{kind}.display_name.{suffix}"), message)
}

type Descriptors<'a> = HashMap<&'a StageId, (bool, &'a OperatorConfigDescriptor)>;

fn validate_references(
    channel: &ChannelConfig,
    descriptors: &Descriptors<'_>,
    current: (usize, usize),
    schema: &ParameterSchema,
    value: &ParameterValue,
    path: ParameterPath,
) -> Result<(), AppCommandError> {
    match (schema, value) {
        (ParameterSchema::Object { fields }, ParameterValue::Object(values)) => {
            for field in fields {
                if let Some((_, value)) = values
                    .iter()
                    .find(|(name, _)| name == field.field_id.as_str())
                {
                    validate_references(
                        channel,
                        descriptors,
                        current,
                        &field.schema,
                        value,
                        path.clone()
                            .with(ParameterPathSegment::Field(field.field_id.clone())),
                    )?;
                }
            }
        }
        (ParameterSchema::Array { item_schema, .. }, ParameterValue::Array(values)) => {
            for (index, value) in values.iter().enumerate() {
                validate_references(
                    channel,
                    descriptors,
                    current,
                    item_schema,
                    value,
                    path.clone()
                        .with_index(index)
                        .expect("usize index must fit u64"),
                )?;
            }
        }
        (
            ParameterSchema::StageOutputReference {
                expected_stage_output_type,
                expected_field_type,
            },
            ParameterValue::Object(values),
        ) => {
            let stage_text = string_member(values, "stage_id");
            let field_text = string_member(values, "field_id");
            let target = channel
                .stages
                .iter()
                .position(|stage| stage.stage_id.as_str() == stage_text);
            let Some(target) = target else {
                return invalid(
                    stage_location(
                        current.0,
                        current.1,
                        StageLocation::Parameters(
                            path.clone().with(ParameterPathSegment::ReferenceStageId),
                        ),
                    ),
                    "reference.stage_not_found",
                    "referenced stage was not found",
                );
            };
            if !channel.stages[target].enabled {
                return invalid(
                    stage_location(
                        current.0,
                        current.1,
                        StageLocation::Parameters(
                            path.clone().with(ParameterPathSegment::ReferenceStageId),
                        ),
                    ),
                    "reference.stage_disabled",
                    "referenced stage is disabled",
                );
            }
            if target >= current.1 {
                return invalid(
                    stage_location(
                        current.0,
                        current.1,
                        StageLocation::Parameters(
                            path.clone().with(ParameterPathSegment::ReferenceStageId),
                        ),
                    ),
                    "reference.forward_reference",
                    "referenced stage is not an earlier enabled stage",
                );
            }
            let target_descriptor = descriptors[&channel.stages[target].stage_id].1;
            let field_matches = target_descriptor.stage_output_fields.iter().any(|field| {
                field.field_id.as_str() == field_text && field.value_type == *expected_field_type
            });
            if target_descriptor.stage_output_type != *expected_stage_output_type || !field_matches
            {
                return invalid(
                    stage_location(
                        current.0,
                        current.1,
                        StageLocation::Parameters(
                            path.with(ParameterPathSegment::ReferenceFieldId),
                        ),
                    ),
                    "reference.output_type_mismatch",
                    "referenced output type or field type does not match",
                );
            }
        }
        _ => {}
    }
    Ok(())
}

fn string_member<'a>(values: &'a [(String, ParameterValue)], name: &str) -> &'a str {
    values
        .iter()
        .find_map(|(key, value)| (key == name).then_some(value))
        .and_then(|value| match value {
            ParameterValue::String(value) => Some(value.as_str()),
            _ => None,
        })
        .expect("parameter shape was validated first")
}

struct DecisionEnvironment<'a> {
    descriptors: Descriptors<'a>,
}
impl ExpressionTypeEnvironment for DecisionEnvironment<'_> {
    fn reference_type(
        &self,
        stage_id: &StageId,
        field_id: &DecisionFieldId,
    ) -> Result<super::model::ExpressionType, ReferenceTypeError> {
        let Some(&(enabled, descriptor)) = self.descriptors.get(stage_id) else {
            return Err(ReferenceTypeError::StageNotFound);
        };
        if !enabled {
            return Err(ReferenceTypeError::StageDisabled);
        }
        let decision_field = descriptor
            .decision_fields
            .iter()
            .find(|field| &field.field_id == field_id)
            .ok_or(ReferenceTypeError::FieldNotFound)?;
        descriptor
            .stage_output_fields
            .iter()
            .find(|field| field.field_id == decision_field.output_field_id)
            .filter(|field| field.value_type == decision_field.value_type)
            .map(|_| decision_field.value_type)
            .ok_or(ReferenceTypeError::FieldNotFound)
    }
}

pub(super) fn channel_location(index: usize, field: ChannelLocation) -> ConfigLocation {
    ConfigLocation::channel(index, field).expect("usize index must fit u64")
}
fn stage_location(ci: usize, index: usize, location: StageLocation) -> ConfigLocation {
    ConfigLocation::stage(ci, index, location).expect("usize index must fit u64")
}
fn invalid<T>(
    location: ConfigLocation,
    code: &str,
    diagnostic: &str,
) -> Result<T, AppCommandError> {
    Err(AppCommandError::ConfigInvalid {
        location,
        code: code.into(),
        diagnostic: diagnostic.into(),
    })
}

#[cfg(test)]
#[path = "validation_tests.rs"]
mod tests;
