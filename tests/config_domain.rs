use true_strike::domain::id::{DecisionFieldId, OperatorId, ParameterFieldId, StageOutputFieldId};
use true_strike::scheme::{
    AppCommandError, DecisionFieldDescriptor, DecisionRule, ExpressionType,
    OperatorConfigDescriptor, OperatorConfigRegistry, ParameterContract, ParameterField,
    ParameterSchema, ParameterValue, StageOutputFieldDescriptor, StageOutputType, decode, encode,
    validate_config,
};

struct Registry(Vec<OperatorConfigDescriptor>);

impl OperatorConfigRegistry for Registry {
    fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        self.0
            .iter()
            .find(|descriptor| &descriptor.operator_id == id)
    }
}

fn field(name: &str, schema: ParameterSchema) -> ParameterField {
    ParameterField {
        field_id: ParameterFieldId::new(name).unwrap(),
        required: true,
        schema,
    }
}

fn float_object(names: &[&str]) -> ParameterSchema {
    ParameterSchema::Object {
        fields: names
            .iter()
            .map(|name| {
                field(
                    name,
                    ParameterSchema::Float64 {
                        minimum: None,
                        maximum: None,
                    },
                )
            })
            .collect(),
    }
}

fn registry() -> Registry {
    let empty = |operator_id: &str| OperatorConfigDescriptor {
        operator_id: OperatorId::new(operator_id).unwrap(),
        parameter_contract: ParameterContract {
            schema: ParameterSchema::Object { fields: vec![] },
            validation_rules: vec![],
        },
        stage_output_type: StageOutputType("empty".into()),
        stage_output_fields: vec![],
        decision_fields: vec![],
    };
    Registry(vec![
        OperatorConfigDescriptor {
            operator_id: OperatorId::new("color_mean_match").unwrap(),
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Object {
                    fields: vec![
                        field("roi", float_object(&["x", "y", "width", "height"])),
                        field("target", float_object(&["h_deg", "s", "v"])),
                        field("tolerance", float_object(&["h_deg", "s", "v"])),
                    ],
                },
                validation_rules: vec![],
            },
            stage_output_type: StageOutputType("color_match".into()),
            stage_output_fields: vec![StageOutputFieldDescriptor {
                field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: ExpressionType::Bool,
            }],
            decision_fields: vec![DecisionFieldDescriptor {
                field_id: DecisionFieldId::new("matched").unwrap(),
                output_field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: ExpressionType::Bool,
            }],
        },
        empty("noop"),
    ])
}

fn assert_config_invalid(bytes: &[u8], expected_code: &str) {
    let config = decode(bytes).expect("domain-invalid input must still decode");
    match validate_config(&config, &registry()) {
        Err(AppCommandError::ConfigInvalid { code, .. }) => assert_eq!(code, expected_code),
        other => panic!("expected ConfigInvalid({expected_code}), got {other:?}"),
    }
}

#[test]
fn documented_example_validates_encodes_and_round_trips_logically() {
    let registry = registry();
    let decoded = decode(include_bytes!("fixtures/config/core_documented_v1.json")).unwrap();
    validate_config(&decoded, &registry).unwrap();
    let canonical = encode(&decoded, &registry).unwrap();
    assert!(canonical.ends_with(b"\n"));
    assert!(!canonical.ends_with(b"\n\n"));
    let decoded_again = decode(&canonical).unwrap();
    validate_config(&decoded_again, &registry).unwrap();
    assert_eq!(decoded_again, decoded);
    assert_eq!(encode(&decoded_again, &registry).unwrap(), canonical);
}

#[test]
fn complete_samples_cover_empty_disabled_and_all_decision_rule_forms() {
    let registry = registry();
    let cases = [
        br#"{"format_version":1,"scheme_id":"empty","revision":1,"name":"Empty","stages":[],"decision_rule":{"kind":"always_pass"}}"#.as_slice(),
        br#"{"format_version":1,"scheme_id":"disabled","revision":1,"name":"Disabled","stages":[{"stage_id":"off","operator_id":"noop","enabled":false,"parameters":{}}],"decision_rule":{"kind":"always_fail"}}"#.as_slice(),
        br#"{"format_version":1,"scheme_id":"expression","revision":1,"name":"Expression","stages":[{"stage_id":"check","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.1,"y":0.1,"width":0.8,"height":0.8},"target":{"h_deg":120.0,"s":0.5,"v":0.5},"tolerance":{"h_deg":10.0,"s":0.1,"v":0.1}}}],"decision_rule":{"kind":"expression","expression":{"kind":"stage_output_ref","stage_id":"check","field_id":"matched"}}}"#.as_slice(),
    ];
    for bytes in cases {
        let config = decode(bytes).unwrap();
        validate_config(&config, &registry).unwrap();
        let encoded = encode(&config, &registry).unwrap();
        assert_eq!(decode(&encoded).unwrap(), config);
    }
}

#[test]
fn decode_and_config_invalid_are_distinct_classification_matrices() {
    let decode_failures: &[&[u8]] = &[
        b"\xef\xbb\xbf{}",
        b"{",
        br#"{"format_version":1,"format_version":1,"scheme_id":"a","revision":1,"name":"A","stages":[],"decision_rule":{"kind":"always_pass"}}"#,
        br#"{"format_version":1,"scheme_id":"a","revision":1,"name":"A","stages":[],"decision_rule":{"kind":"always_pass"},"extra":true}"#,
        br#"{"format_version":1,"scheme_id":"a","revision":1,"name":"A","stages":[],"decision_rule":{"kind":"unknown"}}"#,
        br#"{"format_version":1,"scheme_id":"a","revision":1,"name":"A","stages":[],"decision_rule":{"kind":"expression","expression":{"kind":"compare","operator":"unknown","left":{"kind":"literal","type":"bool","value":true},"right":{"kind":"literal","type":"bool","value":true}}}}"#,
        br#"{"format_version":1,"scheme_id":"a","revision":1.0,"name":"A","stages":[],"decision_rule":{"kind":"always_pass"}}"#,
    ];
    for bytes in decode_failures {
        assert!(decode(bytes).is_err(), "input should fail Decode");
    }

    assert_config_invalid(
        br#"{"format_version":1,"scheme_id":"A","revision":1,"name":"A","stages":[],"decision_rule":{"kind":"always_pass"}}"#,
        "scheme.invalid_id",
    );
    assert_config_invalid(
        br#"{"format_version":1,"scheme_id":"a","revision":0,"name":"A","stages":[],"decision_rule":{"kind":"always_pass"}}"#,
        "revision.invalid",
    );
    assert_config_invalid(
        br#"{"format_version":1,"scheme_id":"a","revision":1,"name":" A","stages":[],"decision_rule":{"kind":"always_pass"}}"#,
        "name.invalid_character",
    );
    assert_config_invalid(
        br#"{"format_version":1,"scheme_id":"a","revision":1,"name":"A","stages":[{"stage_id":"x","operator_id":"noop","enabled":true,"parameters":{}},{"stage_id":"x","operator_id":"noop","enabled":true,"parameters":{}}],"decision_rule":{"kind":"always_pass"}}"#,
        "stage.duplicate_id",
    );
    assert_config_invalid(
        br#"{"format_version":1,"scheme_id":"a","revision":1,"name":"A","stages":[{"stage_id":"x","operator_id":"missing","enabled":true,"parameters":{}}],"decision_rule":{"kind":"always_pass"}}"#,
        "operator.unknown",
    );
    assert_config_invalid(
        br#"{"format_version":1,"scheme_id":"a","revision":1,"name":"A","stages":[{"stage_id":"x","operator_id":"noop","enabled":true,"parameters":null}],"decision_rule":{"kind":"always_pass"}}"#,
        "operator.noop.parameter.invalid_type",
    );
}

#[test]
fn documented_numbers_keep_float_category() {
    let config = decode(include_bytes!("fixtures/config/core_documented_v1.json")).unwrap();
    let ParameterValue::Object(parameters) = &config.stages[0].parameters else {
        panic!("parameters must be an object");
    };
    let ParameterValue::Object(roi) = &parameters[0].1 else {
        panic!("roi must be an object");
    };
    assert!(matches!(roi[0].1, ParameterValue::Float64(_)));
    assert!(matches!(config.decision_rule, DecisionRule::Expression(_)));
}
