use super::*;

mod formal_registry_tests {
    use super::super::*;

    #[test]
    fn formal_registry_contains_qualified_operators_in_stable_order() {
        let registry = OperatorRegistry::formal();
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
                    < crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD
            );
        }
    }
}

fn id(value: &str) -> ParameterFieldId {
    ParameterFieldId::new(value).unwrap()
}
fn operator() -> OperatorId {
    OperatorId::new("test").unwrap()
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

fn stable_schema_error_mapper(mut error: ParameterValidationError) -> ParameterValidationError {
    error.code = "operator.test.parameter.mapped_schema_error".into();
    error
}

fn alternate_schema_error_mapper(mut error: ParameterValidationError) -> ParameterValidationError {
    error.code = "operator.test.parameter.alternate_schema_error".into();
    error
}

fn enum_specific_schema_error_mapper(
    mut error: ParameterValidationError,
) -> ParameterValidationError {
    error.code = if error.code.ends_with(".invalid_enum") {
        "operator.test.parameter.enum_schema_error"
    } else {
        "operator.test.parameter.mapped_schema_error"
    }
    .into();
    error
}

fn path_corrupting_schema_error_mapper(
    mut error: ParameterValidationError,
) -> ParameterValidationError {
    if !error.path.segments.is_empty() {
        error.path = ParameterPath::root();
    }
    error.code = "operator.test.parameter.mapped_schema_error".into();
    error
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

fn relation_error(_: &ParameterValue) -> Result<(), ParameterValidationError> {
    Err(ParameterValidationError {
        path: ParameterPath::root(),
        code: "operator.test.parameter.relation_error".into(),
        diagnostic: "relation failed".into(),
    })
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

fn never_build(
    _: &ParameterValue,
) -> std::sync::Arc<dyn crate::inspection::operator::ExecutableOperator> {
    panic!("test builder is never invoked")
}

pub(crate) fn full_descriptor(id_value: &str) -> OperatorDescriptor {
    let operator_id = OperatorId::new(id_value).unwrap();
    let output_field = StageOutputFieldDescriptor {
        field_id: StageOutputFieldId::new("matched").unwrap(),
        value_type: ExpressionType::Bool,
    };
    let decision_field = DecisionFieldDescriptor {
        field_id: DecisionFieldId::new("matched").unwrap(),
        output_field_id: output_field.field_id.clone(),
        value_type: ExpressionType::Bool,
    };
    let output_type = StageOutputType("test.output.v1".into());
    let config = OperatorConfigDescriptor {
        operator_id,
        parameter_contract: ParameterContract {
            schema: ParameterSchema::Bool,
            schema_error_mapper: None,
            validation_rules: vec![],
        },
        stage_output_type: output_type.clone(),
        stage_output_fields: vec![output_field.clone()],
        decision_fields: vec![decision_field.clone()],
    };
    OperatorDescriptor {
        config,
        input_contract: InputContract {
            frame_access: FrameAccess::Required,
            prior_outputs: vec![],
            derived_artifacts: vec![],
        },
        output_contract: OutputContract {
            stage_output_type: output_type,
            stage_output_fields: vec![output_field],
            decision_fields: vec![decision_field],
            measurements: vec![],
            defects: vec![],
            visualization: vec![],
        },
        build_contract: BuildContract {
            typed_parameter_type: "TestParameters",
            executable_operator_type: "TestOperator",
            builder: never_build,
            postconditions: "immutable executable",
        },
        execution_contract: ExecutionContract {
            error_codes: vec![ExecutionErrorDescriptor {
                code: format!("operator.{id_value}.execution.failed"),
            }],
            determinism_contract: "same explicit inputs produce same output".into(),
            resource_contract: "constant temporary memory".into(),
        },
        cancellation_contract: CancellationContract {
            observation_mode: CancellationObservationMode::BoundedByWholeInvocation,
            checkpoints: vec![],
            max_work_between_checkpoints: String::new(),
            max_cancel_latency: std::time::Duration::from_millis(99),
            cleanup_contract: "no retained borrows".into(),
        },
        parameter_error_codes: vec![ParameterErrorDescriptor {
            code: format!("operator.{id_value}.parameter.invalid"),
            path: ParameterPath::root(),
        }],
        artifact_error_codes: vec!["artifact.test.execution.failed".into()],
        editor_display_name: format!("Display {id_value}"),
    }
}

#[test]
fn valid_registry_has_deterministic_read_only_queries() {
    let registry = OperatorRegistry::new(
        vec![full_descriptor("first"), full_descriptor("second")],
        std::time::Duration::from_millis(300),
    );
    assert_eq!(registry.descriptors().count(), 2);
    assert_eq!(
        registry
            .get(&OperatorId::new("second").unwrap())
            .unwrap()
            .operator_id
            .as_str(),
        "second"
    );
    assert!(registry.get(&OperatorId::new("missing").unwrap()).is_none());
    assert_eq!(
        registry.descriptors().next().unwrap().editor_display_name,
        "Display first"
    );
}

#[test]
#[should_panic(expected = "duplicate OperatorId")]
fn duplicate_operator_ids_are_rejected() {
    OperatorRegistry::new(
        vec![full_descriptor("same"), full_descriptor("same")],
        std::time::Duration::from_secs(1),
    );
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

#[test]
#[should_panic(expected = "strictly below")]
fn cancellation_bound_equal_to_grace_is_rejected() {
    OperatorRegistry::new(
        vec![full_descriptor("test")],
        std::time::Duration::from_millis(299),
    );
}

#[test]
fn malformed_mapping_and_error_namespaces_are_rejected() {
    let mut mapping = full_descriptor("mapping");
    mapping.output_contract.decision_fields[0].value_type = ExpressionType::String;
    assert!(
        std::panic::catch_unwind(|| OperatorRegistry::new(
            vec![mapping],
            std::time::Duration::from_secs(1)
        ))
        .is_err()
    );

    let mut parameter = full_descriptor("parameter");
    parameter.parameter_error_codes[0].code = "parameters.invalid".into();
    assert!(
        std::panic::catch_unwind(|| OperatorRegistry::new(
            vec![parameter],
            std::time::Duration::from_secs(1)
        ))
        .is_err()
    );

    let mut execution = full_descriptor("execution");
    execution.execution_contract.error_codes[0].code = "wrong.execution.failed".into();
    assert!(
        std::panic::catch_unwind(|| OperatorRegistry::new(
            vec![execution],
            std::time::Duration::from_secs(1)
        ))
        .is_err()
    );

    let mut artifact = full_descriptor("artifact");
    artifact.artifact_error_codes[0] = "artifact.test.parameter.failed".into();
    assert!(
        std::panic::catch_unwind(|| OperatorRegistry::new(
            vec![artifact],
            std::time::Duration::from_secs(1)
        ))
        .is_err()
    );
}

#[test]
fn duplicate_fields_invalid_types_and_incomplete_contracts_are_rejected() {
    let mut duplicate = full_descriptor("duplicate");
    duplicate
        .output_contract
        .stage_output_fields
        .push(duplicate.output_contract.stage_output_fields[0].clone());
    duplicate.config.stage_output_fields = duplicate.output_contract.stage_output_fields.clone();
    assert!(
        std::panic::catch_unwind(|| OperatorRegistry::new(
            vec![duplicate],
            std::time::Duration::from_secs(1)
        ))
        .is_err()
    );

    let mut invalid_type = full_descriptor("invalid_type");
    invalid_type.output_contract.stage_output_type = StageOutputType("Bad Type".into());
    invalid_type.config.stage_output_type = invalid_type.output_contract.stage_output_type.clone();
    assert!(
        std::panic::catch_unwind(|| OperatorRegistry::new(
            vec![invalid_type],
            std::time::Duration::from_secs(1)
        ))
        .is_err()
    );

    let mut incomplete = full_descriptor("incomplete");
    incomplete.execution_contract.resource_contract.clear();
    assert!(
        std::panic::catch_unwind(|| OperatorRegistry::new(
            vec![incomplete],
            std::time::Duration::from_secs(1)
        ))
        .is_err()
    );
}

#[test]
#[should_panic(expected = "invalid editor display name")]
fn empty_editor_display_names_are_rejected() {
    let mut descriptor = full_descriptor("bad_display_empty");
    descriptor.editor_display_name = String::new();
    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}

#[test]
#[should_panic(expected = "invalid editor display name")]
fn oversized_editor_display_names_are_rejected() {
    let mut descriptor = full_descriptor("bad_display_oversized");
    descriptor.editor_display_name = "x".repeat(129);
    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}

#[test]
#[should_panic(expected = "invalid editor display name")]
fn control_character_editor_display_names_are_rejected() {
    let mut descriptor = full_descriptor("bad_display_control");
    descriptor.editor_display_name = "bad\nname".into();
    OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1));
}

#[test]
fn visualization_descriptors_reject_duplicates_order_geometry_and_maxima() {
    use crate::inspection::result::{
        VisualizationCoordinateSystem as Coordinate, VisualizationGeometryKind as Kind,
        VisualizationSemantic as Semantic,
    };
    let item = |semantic, geometry_kind, max_elements| VisualizationDescriptor {
        semantic,
        geometry_kind,
        coordinate_system: Coordinate::FramePixelTopLeftV1,
        max_elements,
    };
    let rejected = |visualization| {
        let mut descriptor = full_descriptor("visualization_test");
        descriptor.output_contract.visualization = visualization;
        std::panic::catch_unwind(|| {
            OperatorRegistry::new(vec![descriptor], std::time::Duration::from_secs(1))
        })
        .is_err()
    };
    assert!(rejected(vec![
        item(Semantic::BestMatch, Kind::PixelPointSet, 1),
        item(Semantic::BestMatch, Kind::PixelPointSet, 1),
    ]));
    assert!(rejected(vec![
        item(Semantic::BestMatch, Kind::PixelPointSet, 1),
        item(Semantic::ExpectedTemplate, Kind::PixelPointSet, 1),
    ]));
    assert!(rejected(vec![item(
        Semantic::SearchRegion,
        Kind::PixelPointSet,
        1
    )]));
    assert!(rejected(vec![item(
        Semantic::ExpectedTemplate,
        Kind::PixelPointSet,
        VisualizationDescriptor::MAX_POINT_ELEMENTS + 1,
    )]));

    let mut valid = full_descriptor("visualization_valid");
    valid.output_contract.visualization = vec![
        item(Semantic::SearchRegion, Kind::PixelRect, 1),
        item(Semantic::MissingTemplate, Kind::PixelPointSet, 0),
    ];
    OperatorRegistry::new(vec![valid], std::time::Duration::from_secs(1));
}

#[test]
fn formal_color_stays_empty_and_shape_declares_four_visualizations() {
    let registry = OperatorRegistry::formal();
    let mut descriptors = registry.descriptors();
    assert!(
        descriptors
            .next()
            .unwrap()
            .output_contract
            .visualization
            .is_empty()
    );
    assert_eq!(
        descriptors
            .next()
            .unwrap()
            .output_contract
            .visualization
            .len(),
        4
    );
    assert!(descriptors.next().is_none());
}
