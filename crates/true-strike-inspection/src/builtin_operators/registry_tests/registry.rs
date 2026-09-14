use super::*;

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
        registry
            .descriptors()
            .next()
            .unwrap()
            .config
            .editor_display_name,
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
