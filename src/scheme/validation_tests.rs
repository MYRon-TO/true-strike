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
