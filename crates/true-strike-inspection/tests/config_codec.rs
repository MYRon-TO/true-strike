use true_strike_domain::id::{ChannelId, OperatorId, ParameterFieldId, SchemeId, StageId};
use true_strike_inspection::{
    config::{
        ChannelConfig, ConfigLoadPhase, DecisionRule, InspectionSchemeConfig,
        OperatorConfigDescriptor, OperatorConfigRegistry, ParameterContract, ParameterValue,
        StageConfig, decode, encode, validate_config,
    },
    descriptor::{OperatorRegistry, ParameterField, ParameterSchema, StageOutputType},
    plan::build_inspection_plan,
};

fn cancellation_grace_period_fixture() -> std::time::Duration {
    std::time::Duration::from_secs(10)
}

#[test]
fn documented_fixture_materializes_with_numeric_categories_and_order() {
    let config = decode(include_bytes!(
        "../../../tests/fixtures/config/documented_v3.json"
    ))
    .unwrap();
    let ParameterValue::Object(fields) = &config.channels[0].stages[0].parameters else {
        panic!("object")
    };
    assert_eq!(fields[0].0, "null_kept");
    assert!(matches!(fields[0].1, ParameterValue::Null));
    assert!(matches!(fields[1].1, ParameterValue::Int64(-2)));
    assert!(matches!(fields[2].1, ParameterValue::Float64(_)));
}

#[test]
fn all_object_levels_reject_duplicates() {
    let parameter_duplicate = br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"a","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"a","display_name":"Stage","operator_id":"a","enabled":true,"parameters":{"x":1,"x":2}}]}],"decision_rule":{"kind":"always_pass"}}"#;
    assert!(decode(parameter_duplicate).is_err());
    let expression_duplicate = br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"a","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"expression","expression":{"kind":"not","operand":{"kind":"literal","kind":"literal","type":"bool","value":true}}}}"#;
    assert!(decode(expression_duplicate).is_err());
}

#[test]
fn constant_decision_rules_reject_extra_fields() {
    for kind in ["always_pass", "always_fail"] {
        let input = format!(
            r#"{{"format_version":3,"scheme_id":"a","revision":1,"name":"a","channels":[{{"channel_id":"main","display_name":"Main","stages":[]}}],"decision_rule":{{"kind":"{kind}","extra":true}}}}"#
        );
        let error = decode(input.as_bytes()).unwrap_err();
        assert_eq!(error.phase(), ConfigLoadPhase::Decode);
    }
}

#[test]
fn strict_syntax_required_fields_and_outer_field_order_are_enforced() {
    let trailing_comma = br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"a","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"},}"#;
    assert_eq!(
        decode(trailing_comma).unwrap_err().phase(),
        ConfigLoadPhase::Decode
    );

    let missing_name = br#"{"format_version":3,"scheme_id":"a","revision":1,"channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#;
    assert_eq!(
        decode(missing_name).unwrap_err().phase(),
        ConfigLoadPhase::Decode
    );

    let reordered = br#"{"decision_rule":{"kind":"always_pass"},"channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"name":"a","revision":1,"scheme_id":"a","format_version":3}"#;
    let config = decode(reordered).expect("outer object field order must not be significant");
    assert_eq!(config.scheme_id.as_str(), "a");
    assert_eq!(config.revision, 1);
    assert!(config.channels[0].stages.is_empty());
    assert!(matches!(config.decision_rule, DecisionRule::AlwaysPass));
}

#[test]
fn version_and_stage_display_name_wire_contract_is_strict() {
    let versions: &[&[u8]] = &[
        include_bytes!("../../../tests/fixtures/config/rejected_v1.json"),
        include_bytes!("../../../tests/fixtures/config/rejected_v2.json"),
        br#"[3,"a",1,"A",[],{"kind":"always_pass"}]"#,
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[["main","Main",[]]],"decision_rule":{"kind":"always_pass"}}"#,
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main"}],"decision_rule":{"kind":"always_pass"}}"#,
        br#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","decision_rule":{"kind":"always_pass"}}"#,
        br#"{"format_version":4,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        br#"{"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        br#"{"format_version":3.0,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
        br#"{"format_version":"3","scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[]}],"decision_rule":{"kind":"always_pass"}}"#,
    ];
    for input in versions {
        assert_eq!(decode(input).unwrap_err().phase(), ConfigLoadPhase::Decode);
    }

    let valid = r#"{"format_version":3,"scheme_id":"a","revision":1,"name":"A","channels":[{"channel_id":"main","display_name":"Main","stages":[{"stage_id":"s","display_name":"Stage","operator_id":"a","enabled":true,"parameters":{}}]}],"decision_rule":{"kind":"always_pass"}}"#;
    for invalid in [
        valid.replace(r#""format_version":3"#, r#""format_version":2"#),
        valid.replace(r#""channel_id":"main","#, ""),
        valid.replace(r#""display_name":"Main","#, ""),
        valid.replace(r#""stages""#, r#""unknown""#),
        valid.replace(
            r#""channel_id":"main""#,
            r#""channel_id":"main","channel_id":"other""#,
        ),
        valid.replace("\"display_name\":\"Stage\",", ""),
        valid.replace(
            "\"display_name\":\"Stage\"",
            "\"display_name\":\"Stage\",\"display_name\":\"Again\"",
        ),
        valid.replace("\"display_name\":\"Stage\"", "\"display_name\":1"),
        valid.replace(
            "\"display_name\":\"Stage\"",
            "\"display_name\":\"Stage\",\"extra\":true",
        ),
    ] {
        assert_eq!(
            decode(invalid.as_bytes()).unwrap_err().phase(),
            ConfigLoadPhase::Decode
        );
    }
}

#[test]
fn failures_expose_decode_phase_without_paths_or_io() {
    let error = decode(&[0xff]).unwrap_err();
    assert_eq!(error.phase(), ConfigLoadPhase::Decode);
    assert!(!error.diagnostic().is_empty());
}

struct Registry(OperatorConfigDescriptor);
impl OperatorConfigRegistry for Registry {
    fn get(&self, id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        (&self.0.operator_id == id).then_some(&self.0)
    }

    fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_> {
        Box::new(std::iter::once(&self.0))
    }
}

fn registry() -> Registry {
    let field = |name: &str, schema| ParameterField {
        field_id: ParameterFieldId::new(name).unwrap(),
        required: true,
        schema,
    };
    Registry(OperatorConfigDescriptor {
        operator_id: OperatorId::new("codec_operator").unwrap(),
        editor_display_name: "Codec".into(),
        editor_capability: None,
        authoring_capability: None,
        parameter_contract: ParameterContract {
            schema: ParameterSchema::Object {
                fields: vec![
                    field(
                        "text",
                        ParameterSchema::String {
                            min_length: 0,
                            max_length: 100,
                        },
                    ),
                    field(
                        "float",
                        ParameterSchema::Float64 {
                            minimum: None,
                            maximum: None,
                        },
                    ),
                    field(
                        "negative_zero",
                        ParameterSchema::Float64 {
                            minimum: None,
                            maximum: None,
                        },
                    ),
                    field(
                        "exponent",
                        ParameterSchema::Float64 {
                            minimum: None,
                            maximum: None,
                        },
                    ),
                    field(
                        "integer",
                        ParameterSchema::Int64 {
                            minimum: None,
                            maximum: None,
                        },
                    ),
                    field(
                        "items",
                        ParameterSchema::Array {
                            item_schema: Box::new(ParameterSchema::Int64 {
                                minimum: None,
                                maximum: None,
                            }),
                            min_items: 0,
                            max_items: 10,
                        },
                    ),
                ],
            },
            schema_error_mapper: None,
            validation_rules: vec![],
        },
        stage_output_type: StageOutputType("none".into()),
        stage_output_fields: vec![],
        decision_fields: vec![],
    })
}

#[test]
fn encode_is_canonical_validated_and_round_trips() {
    let registry = registry();
    let config = InspectionSchemeConfig {
        scheme_id: SchemeId::new("scheme_a").unwrap(),
        revision: 7,
        name: "颜色 \"检查\"".into(),
        channels: vec![ChannelConfig {
            channel_id: ChannelId::new("main").unwrap(),
            display_name: "Main".into(),
            stages: vec![StageConfig {
                stage_id: StageId::new("stage_a").unwrap(),
                display_name: "Stage A".into(),
                operator_id: OperatorId::new("codec_operator").unwrap(),
                enabled: true,
                parameters: ParameterValue::Object(vec![
                    (
                        "items".into(),
                        ParameterValue::Array(vec![
                            ParameterValue::Int64(2),
                            ParameterValue::Int64(1),
                        ]),
                    ),
                    ("integer".into(), ParameterValue::Int64(1)),
                    (
                        "exponent".into(),
                        ParameterValue::Float64(
                            true_strike_inspection::config::FiniteF64::new(1e100).unwrap(),
                        ),
                    ),
                    (
                        "negative_zero".into(),
                        ParameterValue::Float64(
                            true_strike_inspection::config::FiniteF64::new(-0.0).unwrap(),
                        ),
                    ),
                    (
                        "float".into(),
                        ParameterValue::Float64(
                            true_strike_inspection::config::FiniteF64::new(1.0).unwrap(),
                        ),
                    ),
                    ("text".into(), ParameterValue::String("行\n雪".into())),
                ]),
            }],
        }],
        decision_rule: DecisionRule::AlwaysPass,
    };

    let bytes = encode(&config, &registry).unwrap();
    assert_eq!(
        bytes,
        include_bytes!("../../../tests/fixtures/config/canonical_v3.json")
    );
    assert_eq!(encode(&config, &registry).unwrap(), bytes);
    let decoded = decode(&bytes).unwrap();
    validate_config(&decoded, &registry).unwrap();
    assert_eq!(encode(&decoded, &registry).unwrap(), bytes);
    let ParameterValue::Object(fields) = &decoded.channels[0].stages[0].parameters else {
        panic!("object expected")
    };
    assert!(matches!(fields[1].1, ParameterValue::Float64(_)));
    assert!(matches!(fields[4].1, ParameterValue::Int64(1)));

    let mut invalid = config;
    invalid.revision = 0;
    assert!(encode(&invalid, &registry).is_err());
}

fn shape_config(template: ParameterValue) -> InspectionSchemeConfig {
    let f = |value| {
        ParameterValue::Float64(true_strike_inspection::config::FiniteF64::new(value).unwrap())
    };
    InspectionSchemeConfig {
        scheme_id: SchemeId::new("shape_codec").unwrap(),
        revision: 1,
        name: "Shape codec".into(),
        channels: vec![ChannelConfig {
            channel_id: ChannelId::new("main").unwrap(),
            display_name: "Main".into(),
            stages: vec![StageConfig {
                stage_id: StageId::new("shape").unwrap(),
                display_name: "Shape".into(),
                operator_id: OperatorId::new("shape_template_match").unwrap(),
                enabled: true,
                parameters: ParameterValue::Object(vec![
                    (
                        "search_roi".into(),
                        ParameterValue::Object(vec![
                            ("x".into(), f(0.0)),
                            ("y".into(), f(0.0)),
                            ("width".into(), f(1.0)),
                            ("height".into(), f(1.0)),
                        ]),
                    ),
                    ("template".into(), template),
                    ("low_threshold".into(), ParameterValue::Int64(112)),
                    ("high_threshold".into(), ParameterValue::Int64(224)),
                    ("maximum_translation_x_px".into(), ParameterValue::Int64(0)),
                    ("maximum_translation_y_px".into(), ParameterValue::Int64(0)),
                    ("maximum_rotation_deg".into(), f(0.0)),
                    ("maximum_match_distance".into(), f(0.0)),
                    ("minimum_edge_coverage".into(), f(1.0)),
                    ("maximum_missing_ratio".into(), f(0.0)),
                ]),
            }],
        }],
        decision_rule: DecisionRule::AlwaysPass,
    }
}

#[test]
fn maximum_shape_template_round_trips_canonically_and_builds_a_plan() {
    use true_strike_vision::template::{EdgePoint, MAX_EDGE_POINTS, ShapeTemplate};
    let points = (0..MAX_EDGE_POINTS)
        .map(|index| EdgePoint {
            x: (index % 1280) as u16,
            y: (index / 1280) as u16,
        })
        .collect();
    let template =
        true_strike_inspection::operators::shape_template_match::encode_template_parameter(
            &ShapeTemplate::new(1280, 720, points).unwrap(),
        )
        .unwrap();
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let config = shape_config(template);
    let bytes = encode(&config, &registry).unwrap();
    assert!(bytes.ends_with(b"\n"));
    assert!(!bytes.ends_with(b"\n\n"));
    let decoded = decode(&bytes).unwrap();
    validate_config(&decoded, &registry).unwrap();
    assert_eq!(encode(&decoded, &registry).unwrap(), bytes);
    assert_eq!(
        build_inspection_plan(&decoded, &registry)
            .unwrap()
            .channels()[0]
            .executable_stages()
            .len(),
        1
    );
}

#[test]
fn malformed_shape_template_decodes_but_is_config_invalid() {
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let template =
        true_strike_inspection::operators::shape_template_match::encode_template_parameter(
            &true_strike_vision::template::ShapeTemplate::new(
                1280,
                720,
                (0..32)
                    .map(|x| true_strike_vision::template::EdgePoint { x, y: 0 })
                    .collect(),
            )
            .unwrap(),
        )
        .unwrap();
    let ParameterValue::Object(fields) = &template else {
        unreachable!()
    };
    let ParameterValue::String(valid_crc) = &fields
        .iter()
        .find(|(name, _)| name == "integrity_crc32")
        .unwrap()
        .1
    else {
        unreachable!()
    };
    let valid_crc = valid_crc.clone();

    let valid_bytes = encode(&shape_config(template), &registry).unwrap();
    let valid_json = String::from_utf8(valid_bytes).unwrap();
    assert_eq!(valid_json.matches(&valid_crc).count(), 1);
    let invalid_json = valid_json.replacen(&valid_crc, "00000000", 1);
    let decoded = decode(invalid_json.as_bytes())
        .expect("the outer codec must accept a structurally valid template object");

    match validate_config(&decoded, &registry) {
        Err(true_strike_inspection::config::AppCommandError::ConfigInvalid { code, .. }) => {
            assert_eq!(
                code,
                "operator.shape_template_match.parameter.invalid_template"
            )
        }
        other => panic!("expected ConfigInvalid(invalid_template), got {other:?}"),
    }
}

#[test]
fn empty_stages_and_terminal_newline_are_byte_stable_for_constant_rules() {
    let registry = registry();
    for (rule, kind) in [
        (DecisionRule::AlwaysPass, "always_pass"),
        (DecisionRule::AlwaysFail, "always_fail"),
    ] {
        let config = InspectionSchemeConfig {
            scheme_id: SchemeId::new("empty_scheme").unwrap(),
            revision: 1,
            name: "Empty".into(),
            channels: vec![ChannelConfig {
                channel_id: ChannelId::new("main").unwrap(),
                display_name: "Main".into(),
                stages: vec![],
            }],
            decision_rule: rule,
        };
        let expected = format!(
            "{{\n  \"format_version\": 3,\n  \"scheme_id\": \"empty_scheme\",\n  \"revision\": 1,\n  \"name\": \"Empty\",\n  \"channels\": [\n    {{\n      \"channel_id\": \"main\",\n      \"display_name\": \"Main\",\n      \"stages\": []\n    }}\n  ],\n  \"decision_rule\": {{\n    \"kind\": \"{kind}\"\n  }}\n}}\n"
        );
        let bytes = encode(&config, &registry).unwrap();
        assert_eq!(bytes, expected.as_bytes());
        assert!(bytes.ends_with(b"\n"));
        assert!(!bytes.ends_with(b"\n\n"));
    }
}
