//! Deterministic full validation of in-memory scheme configuration.

use std::collections::HashSet;

use crate::domain::id::{DecisionFieldId, StageId};

use super::error::{
    AppCommandError, ConfigLocation, DecisionRuleLocation, ParameterPath, ParameterPathSegment,
    StageLocation,
};
use super::expression::{ExpressionTypeEnvironment, ReferenceTypeError, check_expression};
use super::model::{DecisionRule, InspectionSchemeConfig, ParameterValue};
use super::registry::{
    OperatorConfigDescriptor, OperatorConfigRegistry, ParameterSchema, validate_parameters,
};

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
    for (index, stage) in config.stages.iter().enumerate() {
        if !stage.stage_id.is_valid() {
            return invalid(
                stage_location(index, StageLocation::StageId),
                "stage.invalid_id",
                "stage_id is not a valid identifier",
            );
        }
        if !stage.operator_id.is_valid() {
            return invalid(
                stage_location(index, StageLocation::OperatorId),
                "operator.unknown",
                "operator_id is not valid",
            );
        }
    }
    let mut ids = HashSet::new();
    for (index, stage) in config.stages.iter().enumerate() {
        if !ids.insert(stage.stage_id.clone()) {
            return invalid(
                stage_location(index, StageLocation::StageId),
                "stage.duplicate_id",
                "stage_id is duplicated",
            );
        }
    }
    let mut descriptors = Vec::with_capacity(config.stages.len());
    for (index, stage) in config.stages.iter().enumerate() {
        let Some(descriptor) = registry.get(&stage.operator_id) else {
            return invalid(
                stage_location(index, StageLocation::OperatorId),
                "operator.unknown",
                "operator is not registered",
            );
        };
        descriptors.push(descriptor);
    }
    for (index, (stage, descriptor)) in config.stages.iter().zip(&descriptors).enumerate() {
        if let Err(error) = validate_parameters(
            &stage.operator_id,
            &descriptor.parameter_contract,
            &stage.parameters,
        ) {
            return invalid(
                stage_location(index, StageLocation::Parameters(error.path)),
                &error.code,
                &error.diagnostic,
            );
        }
    }
    for (index, (stage, descriptor)) in config.stages.iter().zip(&descriptors).enumerate() {
        if stage.enabled {
            validate_references(
                config,
                &descriptors,
                index,
                &descriptor.parameter_contract.schema,
                &stage.parameters,
                ParameterPath::root(),
            )?;
        }
    }
    if let DecisionRule::Expression(expression) = &config.decision_rule {
        let environment = DecisionEnvironment {
            config,
            descriptors: &descriptors,
        };
        if let Err(error) = check_expression(expression, &environment) {
            return invalid(
                ConfigLocation::DecisionRule(DecisionRuleLocation::Expression(error.path)),
                error.code.as_str(),
                &error.diagnostic,
            );
        }
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<(), AppCommandError> {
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

fn validate_references(
    config: &InspectionSchemeConfig,
    descriptors: &[&OperatorConfigDescriptor],
    current: usize,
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
                        config,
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
                    config,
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
            let target = config
                .stages
                .iter()
                .position(|stage| stage.stage_id.as_str() == stage_text);
            let Some(target) = target else {
                return invalid(
                    stage_location(
                        current,
                        StageLocation::Parameters(
                            path.clone().with(ParameterPathSegment::ReferenceStageId),
                        ),
                    ),
                    "reference.stage_not_found",
                    "referenced stage was not found",
                );
            };
            if !config.stages[target].enabled {
                return invalid(
                    stage_location(
                        current,
                        StageLocation::Parameters(
                            path.clone().with(ParameterPathSegment::ReferenceStageId),
                        ),
                    ),
                    "reference.stage_disabled",
                    "referenced stage is disabled",
                );
            }
            if target >= current {
                return invalid(
                    stage_location(
                        current,
                        StageLocation::Parameters(
                            path.clone().with(ParameterPathSegment::ReferenceStageId),
                        ),
                    ),
                    "reference.forward_reference",
                    "referenced stage is not an earlier enabled stage",
                );
            }
            let target_descriptor = descriptors[target];
            let field_matches = target_descriptor.stage_output_fields.iter().any(|field| {
                field.field_id.as_str() == field_text && field.value_type == *expected_field_type
            });
            if target_descriptor.stage_output_type != *expected_stage_output_type || !field_matches
            {
                return invalid(
                    stage_location(
                        current,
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
    config: &'a InspectionSchemeConfig,
    descriptors: &'a [&'a OperatorConfigDescriptor],
}
impl ExpressionTypeEnvironment for DecisionEnvironment<'_> {
    fn reference_type(
        &self,
        stage_id: &StageId,
        field_id: &DecisionFieldId,
    ) -> Result<super::model::ExpressionType, ReferenceTypeError> {
        let Some(index) = self
            .config
            .stages
            .iter()
            .position(|stage| &stage.stage_id == stage_id)
        else {
            return Err(ReferenceTypeError::StageNotFound);
        };
        if !self.config.stages[index].enabled {
            return Err(ReferenceTypeError::StageDisabled);
        }
        let decision_field = self.descriptors[index]
            .decision_fields
            .iter()
            .find(|field| &field.field_id == field_id)
            .ok_or(ReferenceTypeError::FieldNotFound)?;
        self.descriptors[index]
            .stage_output_fields
            .iter()
            .find(|field| field.field_id == decision_field.output_field_id)
            .filter(|field| field.value_type == decision_field.value_type)
            .map(|_| decision_field.value_type)
            .ok_or(ReferenceTypeError::FieldNotFound)
    }
}

fn stage_location(index: usize, location: StageLocation) -> ConfigLocation {
    ConfigLocation::stage(index, location).expect("usize index must fit u64")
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
mod tests {
    use super::*;
    use crate::domain::id::{OperatorId, ParameterFieldId, SchemeId, StageOutputFieldId};
    use crate::scheme::model::{Expression, ExpressionType, StageConfig};
    use crate::scheme::registry::{
        DecisionFieldDescriptor, ParameterContract, ParameterField, StageOutputFieldDescriptor,
        StageOutputType,
    };

    struct Registry(Vec<OperatorConfigDescriptor>);
    impl OperatorConfigRegistry for Registry {
        fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
            self.0.iter().find(|item| &item.operator_id == id)
        }
    }
    fn descriptor() -> OperatorConfigDescriptor {
        OperatorConfigDescriptor {
            operator_id: OperatorId::new("consumer").unwrap(),
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Object {
                    fields: vec![ParameterField {
                        field_id: ParameterFieldId::new("input").unwrap(),
                        required: false,
                        schema: ParameterSchema::StageOutputReference {
                            expected_stage_output_type: StageOutputType("result".into()),
                            expected_field_type: ExpressionType::Bool,
                        },
                    }],
                },
                validation_rules: vec![],
            },
            stage_output_type: StageOutputType("result".into()),
            stage_output_fields: vec![StageOutputFieldDescriptor {
                field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: ExpressionType::Bool,
            }],
            decision_fields: vec![DecisionFieldDescriptor {
                field_id: DecisionFieldId::new("matched").unwrap(),
                output_field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: ExpressionType::Bool,
            }],
        }
    }
    fn stage(id: &str, enabled: bool, parameters: ParameterValue) -> StageConfig {
        StageConfig {
            stage_id: StageId::new(id).unwrap(),
            operator_id: OperatorId::new("consumer").unwrap(),
            enabled,
            parameters,
        }
    }
    fn config(stages: Vec<StageConfig>, rule: DecisionRule) -> InspectionSchemeConfig {
        InspectionSchemeConfig {
            scheme_id: SchemeId::new("scheme").unwrap(),
            revision: 1,
            name: "Valid".into(),
            stages,
            decision_rule: rule,
        }
    }
    fn reference(stage: &str) -> ParameterValue {
        ParameterValue::Object(vec![
            ("stage_id".into(), ParameterValue::String(stage.into())),
            ("field_id".into(), ParameterValue::String("matched".into())),
        ])
    }

    #[test]
    fn validation_order_covers_fields_duplicates_registry_and_parameters() {
        let registry = Registry(vec![descriptor()]);
        let mut value = config(vec![], DecisionRule::AlwaysPass);
        value.revision = 0;
        assert_code(validate_config(&value, &registry), "revision.invalid");
        let value = config(
            vec![
                stage("same", true, ParameterValue::Object(vec![])),
                stage("same", true, ParameterValue::Object(vec![])),
            ],
            DecisionRule::AlwaysPass,
        );
        assert_code(validate_config(&value, &registry), "stage.duplicate_id");
        let value = config(
            vec![StageConfig {
                operator_id: OperatorId::new("missing").unwrap(),
                ..stage("one", true, ParameterValue::Object(vec![]))
            }],
            DecisionRule::AlwaysPass,
        );
        assert_code(validate_config(&value, &registry), "operator.unknown");
        let value = config(
            vec![stage("one", true, ParameterValue::Null)],
            DecisionRule::AlwaysPass,
        );
        assert_code(
            validate_config(&value, &registry),
            "operator.consumer.parameter.invalid_type",
        );
    }

    #[test]
    fn enabled_parameter_references_are_backward_enabled_and_type_checked() {
        let registry = Registry(vec![descriptor()]);
        let value = config(
            vec![
                stage(
                    "first",
                    true,
                    ParameterValue::Object(vec![("input".into(), reference("second"))]),
                ),
                stage("second", true, ParameterValue::Object(vec![])),
            ],
            DecisionRule::AlwaysPass,
        );
        assert_code(
            validate_config(&value, &registry),
            "reference.forward_reference",
        );
        let value = config(
            vec![
                stage("first", false, ParameterValue::Object(vec![])),
                stage(
                    "second",
                    true,
                    ParameterValue::Object(vec![("input".into(), reference("first"))]),
                ),
            ],
            DecisionRule::AlwaysPass,
        );
        assert_code(
            validate_config(&value, &registry),
            "reference.stage_disabled",
        );
    }

    #[test]
    fn decision_rules_use_all_enabled_stage_fields_and_empty_configs_are_valid() {
        let registry = Registry(vec![descriptor()]);
        assert!(validate_config(&config(vec![], DecisionRule::AlwaysPass), &registry).is_ok());
        let expression = Expression::StageOutputRef {
            stage_id: StageId::new("one").unwrap(),
            field_id: DecisionFieldId::new("matched").unwrap(),
        };
        assert!(
            validate_config(
                &config(
                    vec![stage("one", true, ParameterValue::Object(vec![]))],
                    DecisionRule::Expression(expression)
                ),
                &registry
            )
            .is_ok()
        );
        let expression = Expression::StageOutputRef {
            stage_id: StageId::new("one").unwrap(),
            field_id: DecisionFieldId::new("matched").unwrap(),
        };
        assert_code(
            validate_config(
                &config(
                    vec![stage("one", false, ParameterValue::Object(vec![]))],
                    DecisionRule::Expression(expression),
                ),
                &registry,
            ),
            "decision_rule.reference_stage_disabled",
        );
    }

    fn assert_code(result: Result<(), AppCommandError>, expected: &str) {
        let AppCommandError::ConfigInvalid { code, .. } = result.unwrap_err() else {
            panic!("config invalid expected")
        };
        assert_eq!(code, expected);
    }
}
