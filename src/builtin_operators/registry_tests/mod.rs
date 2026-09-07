use super::*;
use crate::domain::id::DecisionFieldId;

fn id(value: &str) -> ParameterFieldId {
    ParameterFieldId::new(value).unwrap()
}
fn operator() -> OperatorId {
    OperatorId::new("test").unwrap()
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

fn relation_error(_: &ParameterValue) -> Result<(), ParameterValidationError> {
    Err(ParameterValidationError {
        path: ParameterPath::root(),
        code: "operator.test.parameter.relation_error".into(),
        diagnostic: "relation failed".into(),
    })
}

fn never_build(
    _: &ParameterValue,
) -> std::sync::Arc<dyn crate::execution_contracts::ExecutableOperator> {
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
        editor_display_name: format!("Display {id_value}"),
        editor_capability: None,
        authoring_capability: None,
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
    }
}

mod descriptors;
mod mappers;
mod registry;
