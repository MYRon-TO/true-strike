use super::*;

mod formal_registry_tests {
    use super::super::*;

    #[test]
    fn formal_registry_contains_only_qualified_color_mean_match() {
        let registry = OperatorRegistry::formal();
        let descriptors: Vec<_> = registry.descriptors().collect();
        assert_eq!(descriptors.len(), 1);
        assert_eq!(
            descriptors[0].config.operator_id.as_str(),
            "color_mean_match"
        );
        assert_eq!(
            descriptors[0].cancellation_contract.max_cancel_latency,
            crate::scheme::operators::color_mean_match::MAX_CANCEL_LATENCY
        );
        assert!(
            descriptors[0]
                .cancellation_contract
                .max_cancel_latency
                .checked_add(OperatorRegistry::CORE_CANCELLATION_MARGIN)
                .unwrap()
                < crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD
        );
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
        validation_rules: vec![],
    };
    assert!(validate_parameters(&operator(), &contract, &ParameterValue::Null).is_err());
    assert!(validate_parameters(&operator(), &contract, &ParameterValue::Int64(1)).is_err());
    let reference = ParameterContract {
        schema: ParameterSchema::StageOutputReference {
            expected_stage_output_type: StageOutputType("x".into()),
            expected_field_type: ExpressionType::Bool,
        },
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
