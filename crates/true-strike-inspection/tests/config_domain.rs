use true_strike_domain::id::{DecisionFieldId, OperatorId, ParameterFieldId, StageOutputFieldId};
use true_strike_inspection::{
    config::{
        AppCommandError, ConfigLocation, DecisionRule, OperatorConfigDescriptor,
        OperatorConfigRegistry, ParameterPath, ParameterPathSegment, ParameterValue, StageLocation,
        decode, encode, validate_config,
    },
    descriptor::{
        DecisionFieldDescriptor, ExpressionType, ParameterContract, ParameterField,
        ParameterSchema, StageOutputFieldDescriptor, StageOutputType,
    },
};

struct Registry(Vec<OperatorConfigDescriptor>);

impl OperatorConfigRegistry for Registry {
    fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        self.0
            .iter()
            .find(|descriptor| &descriptor.operator_id == id)
    }

    fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_> {
        Box::new(self.0.iter())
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
        editor_display_name: operator_id.into(),
        editor_capability: None,
        authoring_capability: None,
        parameter_contract: ParameterContract {
            schema: ParameterSchema::Object { fields: vec![] },
            schema_error_mapper: None,
            validation_rules: vec![],
        },
        stage_output_type: StageOutputType("empty".into()),
        stage_output_fields: vec![],
        decision_fields: vec![],
    };
    Registry(vec![
        OperatorConfigDescriptor {
            operator_id: OperatorId::new("color_mean_match").unwrap(),
            editor_display_name: "Color".into(),
            editor_capability: None,
            authoring_capability: None,
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Object {
                    fields: vec![
                        field("roi", float_object(&["x", "y", "width", "height"])),
                        field("target", float_object(&["h_deg", "s", "v"])),
                        field("tolerance", float_object(&["h_deg", "s", "v"])),
                    ],
                },
                schema_error_mapper: None,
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
        OperatorConfigDescriptor {
            operator_id: OperatorId::new("source").unwrap(),
            editor_display_name: "Source".into(),
            editor_capability: None,
            authoring_capability: None,
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Object { fields: vec![] },
                schema_error_mapper: None,
                validation_rules: vec![],
            },
            stage_output_type: StageOutputType("actual_output".into()),
            stage_output_fields: vec![StageOutputFieldDescriptor {
                field_id: StageOutputFieldId::new("value").unwrap(),
                value_type: ExpressionType::Int64,
            }],
            decision_fields: vec![],
        },
        OperatorConfigDescriptor {
            operator_id: OperatorId::new("consumer").unwrap(),
            editor_display_name: "Consumer".into(),
            editor_capability: None,
            authoring_capability: None,
            parameter_contract: ParameterContract {
                schema: ParameterSchema::Object {
                    fields: vec![field(
                        "input",
                        ParameterSchema::StageOutputReference {
                            expected_stage_output_type: StageOutputType("expected_output".into()),
                            expected_field_type: ExpressionType::Int64,
                        },
                    )],
                },
                schema_error_mapper: None,
                validation_rules: vec![],
            },
            stage_output_type: StageOutputType("consumer_output".into()),
            stage_output_fields: vec![],
            decision_fields: vec![],
        },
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
fn documented_dual_channel_example_validates_encodes_and_round_trips_logically() {
    let registry = registry();
    let decoded = decode(include_bytes!(
        "../../../tests/fixtures/config/marked_part_v3.json"
    ))
    .unwrap();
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
        br#"{"format_version":3,"scheme_id":"empty","revision":1,"name":"Empty","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#.as_slice(),
        br#"{"format_version":3,"scheme_id":"disabled","revision":1,"name":"Disabled","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"off","display_name":"Stage","operator_id":"noop","enabled":false,"parameters":{}}]}],"decision_rule":{"kind":"always_fail"}}"#.as_slice(),
        br#"{"format_version":3,"scheme_id":"expression","revision":1,"name":"Expression","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"check","display_name":"Stage","operator_id":"color_mean_match","enabled":true,"parameters":{"roi":{"x":0.1,"y":0.1,"width":0.8,"height":0.8},"target":{"h_deg":120.0,"s":0.5,"v":0.5},"tolerance":{"h_deg":10.0,"s":0.1,"v":0.1}}}]}],"decision_rule":{"kind":"expression","expression":{"kind":"stage_output_ref","stage_id":"check","field_id":"matched"}}}"#.as_slice(),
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
        br#"{"format_version":3,"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"},"extra":true}"#,
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"unknown"}}"#,
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"expression","expression":{"kind":"compare","operator":"unknown","left":{"kind":"literal","type":"bool","value":true},"right":{"kind":"literal","type":"bool","value":true}}}}"#,
        br#"{"format_version":3,"scheme_id":"a","revision":1.0,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
    ];
    for bytes in decode_failures {
        assert!(decode(bytes).is_err(), "input should fail Decode");
    }

    assert_config_invalid(
        br#"{"format_version":3,"scheme_id":"A","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        "scheme.invalid_id",
    );
    assert_config_invalid(
        br#"{"format_version":3,"scheme_id":"a","revision":0,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        "revision.invalid",
    );
    assert_config_invalid(
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":" A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        "name.invalid_character",
    );

    assert_config_invalid(br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[],"decision_rule":{"kind":"always_pass"}}"#, "channels.empty");
    assert_config_invalid(br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"Bad","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#, "channel.invalid_id");
    assert_config_invalid(br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#, "channel.display_name.empty");
    let too_long_name = "x".repeat(129);
    let too_long = format!(
        r#"{{"format_version":3,"scheme_id":"a","revision":1,"name":"{too_long_name}","channels":[{{"channel_id":"main","display_name":"Main","stages":[]}}],"decision_rule":{{"kind":"always_pass"}}}}"#
    );
    assert_config_invalid(too_long.as_bytes(), "name.too_long");

    assert_config_invalid(
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"Bad Id","display_name":"","operator_id":"missing","enabled":true,"parameters":{}}]}],"decision_rule":{"kind":"always_pass"}}"#,
        "stage.display_name.empty",
    );
    assert_config_invalid(
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"x","display_name":"bad\nname","operator_id":"noop","enabled":true,"parameters":{}}]}],"decision_rule":{"kind":"always_pass"}}"#,
        "stage.display_name.invalid_character",
    );
    let too_long_display_name = "界".repeat(129);
    let too_long_stage = format!(
        r#"{{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{{"channel_id":"main","display_name":"Main","stages":[{{"stage_id":"x","display_name":"{too_long_display_name}","operator_id":"noop","enabled":true,"parameters":{{}}}}]}}],"decision_rule":{{"kind":"always_pass"}}}}"#
    );
    assert_config_invalid(too_long_stage.as_bytes(), "stage.display_name.too_long");
    assert_config_invalid(
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"x","display_name":"Stage","operator_id":"noop","enabled":true,"parameters":{}},{"stage_id":"x","display_name":"Stage","operator_id":"noop","enabled":true,"parameters":{}}]}],"decision_rule":{"kind":"always_pass"}}"#,
        "stage.duplicate_id",
    );
    assert_config_invalid(
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"x","display_name":"Stage","operator_id":"missing","enabled":true,"parameters":{}}]}],"decision_rule":{"kind":"always_pass"}}"#,
        "operator.unknown",
    );
    assert_config_invalid(
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"x","display_name":"Stage","operator_id":"noop","enabled":true,"parameters":null}]}],"decision_rule":{"kind":"always_pass"}}"#,
        "operator.noop.parameter.invalid_type",
    );
}

#[test]
fn reference_output_type_mismatch_has_structured_location_and_stable_code() {
    let config = decode(
        br#"{"format_version":3,"scheme_id":"refs","revision":1,"name":"References","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"source_stage","display_name":"Stage","operator_id":"source","enabled":true,"parameters":{}},{"stage_id":"consumer_stage","display_name":"Stage","operator_id":"consumer","enabled":true,"parameters":{"input":{"stage_id":"source_stage","field_id":"value"}}}]}],"decision_rule":{"kind":"always_pass"}}"#,
    )
    .unwrap();

    let error = validate_config(&config, &registry()).unwrap_err();
    let AppCommandError::ConfigInvalid {
        location,
        code,
        diagnostic: _,
    } = error
    else {
        panic!("ConfigInvalid expected");
    };
    assert_eq!(code, "reference.output_type_mismatch");
    assert_eq!(
        location,
        ConfigLocation::Stage {
            channel_index: 0,
            index: 1,
            location: StageLocation::Parameters(
                ParameterPath::root()
                    .with(ParameterPathSegment::Field(
                        ParameterFieldId::new("input").unwrap(),
                    ))
                    .with(ParameterPathSegment::ReferenceFieldId),
            ),
        }
    );
}

#[test]
fn documented_numbers_keep_float_category() {
    let config = decode(include_bytes!(
        "../../../tests/fixtures/config/marked_part_v3.json"
    ))
    .unwrap();
    let ParameterValue::Object(parameters) = &config.channels[0].stages[0].parameters else {
        panic!("parameters must be an object");
    };
    let ParameterValue::Object(roi) = &parameters[0].1 else {
        panic!("roi must be an object");
    };
    assert!(matches!(roi[0].1, ParameterValue::Float64(_)));
    assert!(matches!(config.decision_rule, DecisionRule::Expression(_)));
}
