use super::*;

mod formal_registry_tests {
    use super::super::*;

    #[test]
    fn formal_registry_contains_qualified_operators_in_stable_order() {
        let registry =
            OperatorRegistry::formal(crate::inspection_cancellation_grace_period_fixture());
        let descriptors: Vec<_> = registry.descriptors().collect();
        assert_eq!(
            descriptors
                .iter()
                .map(|descriptor| descriptor.config.operator_id.as_str())
                .collect::<Vec<_>>(),
            ["color_mean_match", "shape_template_match"]
        );
        for descriptor in descriptors {
            assert!(
                descriptor
                    .cancellation_contract
                    .max_cancel_latency
                    .checked_add(OperatorRegistry::CORE_CANCELLATION_MARGIN)
                    .unwrap()
                    < crate::inspection_cancellation_grace_period_fixture()
            );
        }
    }
}

#[test]
fn object_declaration_order_and_array_index_determine_first_error() {
    let schema = ParameterSchema::Object {
        fields: vec![
            ParameterField {
                field_id: id("first"),
                required: true,
                schema: ParameterSchema::Bool,
            },
            ParameterField {
                field_id: id("items"),
                required: true,
                schema: ParameterSchema::Array {
                    item_schema: Box::new(ParameterSchema::Int64 {
                        minimum: Some(0),
                        maximum: None,
                    }),
                    min_items: 1,
                    max_items: 2,
                },
            },
        ],
    };
    let value = ParameterValue::Object(vec![(
        "items".into(),
        ParameterValue::Array(vec![ParameterValue::Int64(-1)]),
    )]);
    let error = validate_parameters(
        &operator(),
        &ParameterContract {
            schema,
            schema_error_mapper: None,
            validation_rules: vec![],
        },
        &value,
    )
    .unwrap_err();
    assert_eq!(error.code, "operator.test.parameter.missing_field");
    assert_eq!(
        error.path.segments,
        vec![ParameterPathSegment::Field(id("first"))]
    );
}

#[test]
fn null_conversion_unknown_fields_and_bad_references_are_rejected() {
    let contract = ParameterContract {
        schema: ParameterSchema::Bool,
        schema_error_mapper: None,
        validation_rules: vec![],
    };
    assert!(validate_parameters(&operator(), &contract, &ParameterValue::Null).is_err());
    assert!(validate_parameters(&operator(), &contract, &ParameterValue::Int64(1)).is_err());
    let reference = ParameterContract {
        schema: ParameterSchema::StageOutputReference {
            expected_stage_output_type: StageOutputType("x".into()),
            expected_field_type: ExpressionType::Bool,
        },
        schema_error_mapper: None,
        validation_rules: vec![],
    };
    let error = validate_parameters(
        &operator(),
        &reference,
        &ParameterValue::Object(vec![(
            "stage_id".into(),
            ParameterValue::String("bad id".into()),
        )]),
    )
    .unwrap_err();
    assert_eq!(
        error.path.segments,
        vec![ParameterPathSegment::ReferenceStageId]
    );
    let error = validate_parameters(
        &operator(),
        &reference,
        &ParameterValue::Object(vec![
            (
                "stage_id".into(),
                ParameterValue::String("valid_stage".into()),
            ),
            (
                "field_id".into(),
                ParameterValue::String("bad field".into()),
            ),
        ]),
    )
    .unwrap_err();
    assert_eq!(
        error.path.segments,
        vec![ParameterPathSegment::ReferenceFieldId]
    );
}

#[test]
fn parameter_contract_equality_compares_mapper_function_identity() {
    let contract = |mapper| ParameterContract {
        schema: ParameterSchema::Bool,
        schema_error_mapper: mapper,
        validation_rules: vec![],
    };
    assert_eq!(
        contract(Some(stable_schema_error_mapper as SchemaErrorMapper)),
        contract(Some(stable_schema_error_mapper as SchemaErrorMapper))
    );
    assert_ne!(
        contract(Some(stable_schema_error_mapper as SchemaErrorMapper)),
        contract(Some(alternate_schema_error_mapper as SchemaErrorMapper))
    );
    assert_ne!(
        contract(None),
        contract(Some(stable_schema_error_mapper as SchemaErrorMapper))
    );
}

#[test]
fn schema_mapper_changes_only_schema_errors_and_preserves_path() {
    let contract = ParameterContract {
        schema: ParameterSchema::Object {
            fields: vec![ParameterField {
                field_id: id("required"),
                required: true,
                schema: ParameterSchema::Bool,
            }],
        },
        schema_error_mapper: Some(stable_schema_error_mapper),
        validation_rules: vec![relation_error],
    };

    let invalid = ParameterValue::Object(vec![]);
    let first = validate_parameters(&operator(), &contract, &invalid).unwrap_err();
    let second = validate_parameters(&operator(), &contract, &invalid).unwrap_err();
    assert_eq!(first, second);
    assert_eq!(first.code, "operator.test.parameter.mapped_schema_error");
    assert_eq!(
        first.path.segments,
        vec![ParameterPathSegment::Field(id("required"))]
    );

    let relation = validate_parameters(
        &operator(),
        &contract,
        &ParameterValue::Object(vec![("required".into(), ParameterValue::Bool(true))]),
    )
    .unwrap_err();
    assert_eq!(relation.code, "operator.test.parameter.relation_error");
    assert!(relation.path.segments.is_empty());
}

#[test]
#[should_panic(expected = "schema mapper produced an undeclared parameter error code")]
fn schema_mapper_output_must_be_declared_by_descriptor() {
    let mut descriptor = full_descriptor("mapper");
    descriptor.config.parameter_contract.schema_error_mapper = Some(stable_schema_error_mapper);
    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}
#[test]
#[should_panic(expected = "schema mapper must preserve error path")]
fn descriptor_mapper_probes_nested_paths() {
    let mut descriptor = full_descriptor("test");
    descriptor.config.parameter_contract = ParameterContract {
        schema: ParameterSchema::Object {
            fields: vec![ParameterField {
                field_id: id("nested"),
                required: true,
                schema: ParameterSchema::Bool,
            }],
        },
        schema_error_mapper: Some(path_corrupting_schema_error_mapper),
        validation_rules: vec![],
    };
    descriptor.parameter_error_codes = vec![ParameterErrorDescriptor {
        code: "operator.test.parameter.mapped_schema_error".into(),
        path: ParameterPath::root(),
    }];

    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}

#[test]
#[should_panic(expected = "schema mapper produced an undeclared parameter error code")]
fn descriptor_mapper_probes_recurse_across_schema_categories() {
    let mut descriptor = full_descriptor("test");
    descriptor.config.parameter_contract = ParameterContract {
        schema: ParameterSchema::Object {
            fields: vec![
                ParameterField {
                    field_id: id("nested"),
                    required: true,
                    schema: ParameterSchema::Object {
                        fields: vec![ParameterField {
                            field_id: id("bounded"),
                            required: true,
                            schema: ParameterSchema::Int64 {
                                minimum: Some(0),
                                maximum: Some(10),
                            },
                        }],
                    },
                },
                ParameterField {
                    field_id: id("choice"),
                    required: false,
                    schema: ParameterSchema::Enum {
                        variants: vec!["allowed".into()],
                    },
                },
                ParameterField {
                    field_id: id("items"),
                    required: false,
                    schema: ParameterSchema::Array {
                        item_schema: Box::new(ParameterSchema::String {
                            min_length: 1,
                            max_length: 8,
                        }),
                        min_items: 1,
                        max_items: 2,
                    },
                },
                ParameterField {
                    field_id: id("reference"),
                    required: false,
                    schema: ParameterSchema::StageOutputReference {
                        expected_stage_output_type: StageOutputType("source.output.v1".into()),
                        expected_field_type: ExpressionType::Bool,
                    },
                },
            ],
        },
        schema_error_mapper: Some(enum_specific_schema_error_mapper),
        validation_rules: vec![],
    };
    descriptor.parameter_error_codes = vec![ParameterErrorDescriptor {
        code: "operator.test.parameter.mapped_schema_error".into(),
        path: ParameterPath::root(),
    }];

    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}
