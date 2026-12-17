use super::*;

use crate::config::model::{Expression, ExpressionType, StageConfig};
use crate::descriptor::{
    DecisionFieldDescriptor, ParameterContract, ParameterField, StageOutputFieldDescriptor,
    StageOutputType,
};
use crate::domain::id::{OperatorId, ParameterFieldId, SchemeId, StageOutputFieldId};

struct Registry(Vec<OperatorConfigDescriptor>);
impl OperatorConfigRegistry for Registry {
    fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        self.0.iter().find(|item| &item.operator_id == id)
    }

    fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_> {
        Box::new(self.0.iter())
    }
}
fn descriptor() -> OperatorConfigDescriptor {
    OperatorConfigDescriptor {
        operator_id: OperatorId::new("consumer").unwrap(),
        editor_display_name: "Consumer".into(),
        editor_capability: None,
        authoring_capability: None,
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
            schema_error_mapper: None,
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
        display_name: format!("Stage {id}"),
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
        channels: vec![ChannelConfig {
            channel_id: ChannelId::new("main").unwrap(),
            display_name: "Main".into(),
            stages,
        }],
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

#[test]
fn stage_display_name_accepts_scalar_boundaries_and_preserves_text() {
    let location = stage_location(0, 7, StageLocation::DisplayName);
    for display_name in ["a".to_owned(), "界".repeat(128), " 😀 ".to_owned()] {
        assert!(validate_stage_display_name(&display_name, location.clone()).is_ok());
    }
}

#[test]
fn stage_display_name_counts_unicode_scalar_values() {
    let location = stage_location(0, 3, StageLocation::DisplayName);
    assert!(validate_stage_display_name("ASCII中文😀", location.clone()).is_ok());
    assert!(validate_stage_display_name(&"😀".repeat(128), location.clone()).is_ok());
    assert_display_name_error(&"界".repeat(129), location, "stage.display_name.too_long");
}

#[test]
fn stage_display_name_rejects_empty_and_control_characters_at_caller_location() {
    let location = stage_location(0, 11, StageLocation::DisplayName);
    assert_display_name_error("", location.clone(), "stage.display_name.empty");
    assert_display_name_error(
        "line\nbreak",
        location,
        "stage.display_name.invalid_character",
    );
}

fn assert_display_name_error(
    display_name: &str,
    expected_location: ConfigLocation,
    expected_code: &str,
) {
    let AppCommandError::ConfigInvalid { location, code, .. } =
        validate_stage_display_name(display_name, expected_location.clone()).unwrap_err()
    else {
        panic!("config invalid expected")
    };
    assert_eq!(location, expected_location);
    assert_eq!(code, expected_code);
}

fn assert_code(result: Result<(), AppCommandError>, expected: &str) {
    let AppCommandError::ConfigInvalid { code, .. } = result.unwrap_err() else {
        panic!("config invalid expected")
    };
    assert_eq!(code, expected);
}

#[test]
fn channel_validation_ignores_unrelated_errors_but_reserves_all_identities() {
    let registry = Registry(vec![descriptor()]);
    let right = ChannelId::new("right").unwrap();
    let mut value = config(
        vec![stage("other", false, ParameterValue::Null)],
        DecisionRule::Expression(Expression::StageOutputRef {
            stage_id: StageId::new("missing").unwrap(),
            field_id: DecisionFieldId::new("matched").unwrap(),
        }),
    );
    value.channels.push(ChannelConfig {
        channel_id: right.clone(),
        display_name: "Main".into(),
        stages: vec![stage("target", true, ParameterValue::Object(vec![]))],
    });
    assert_eq!(
        validate_channel(&value, &right, &registry).unwrap(),
        &value.channels[1]
    );
    value.channels[0].stages[0].parameters = ParameterValue::Object(vec![]);
    assert_code(
        validate_config(&value, &registry),
        "decision_rule.reference_stage_not_found",
    );
    value.channels[0].stages[0].stage_id = StageId::new("target").unwrap();
    for result in [
        validate_config(&value, &registry),
        validate_channel(&value, &right, &registry).map(|_| ()),
    ] {
        assert!(
            matches!(result,Err(AppCommandError::ConfigInvalid{location:ConfigLocation::Stage{channel_index:1,index:0,location:StageLocation::StageId},code,..}) if code=="stage.duplicate_id")
        );
    }
    value.channels[0].channel_id = right.clone();
    assert_code(validate_config(&value, &registry), "channel.duplicate_id");
    assert_code(
        validate_channel(&value, &right, &registry).map(|_| ()),
        "channel.duplicate_id",
    );
}

#[test]
fn operator_references_cannot_cross_channels_in_either_scope() {
    let registry = Registry(vec![descriptor()]);
    let mut value = config(
        vec![stage("source", true, ParameterValue::Object(vec![]))],
        DecisionRule::AlwaysPass,
    );
    let right = ChannelId::new("right").unwrap();
    value.channels.push(ChannelConfig {
        channel_id: right.clone(),
        display_name: "Main".into(),
        stages: vec![stage(
            "target",
            true,
            ParameterValue::Object(vec![("input".into(), reference("source"))]),
        )],
    });
    assert_code(
        validate_config(&value, &registry),
        "reference.stage_not_found",
    );
    assert_code(
        validate_channel(&value, &right, &registry).map(|_| ()),
        "reference.stage_not_found",
    );
}
