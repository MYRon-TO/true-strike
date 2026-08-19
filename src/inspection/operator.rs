//! Synchronous operator execution boundary and runtime output-contract checks.

use std::sync::Arc;

use crate::domain::{frame::Frame, id::StageId};
use crate::inspection::artifact::{
    ArtifactKey, DerivedArtifactOutcome, ErasedArtifactOutcome, ErasedArtifactRequest,
};
use crate::inspection::cancellation::CancellationObserver;
use crate::inspection::result::{
    Defect, Measurement, StageOutput, StageOutputValue, Visualization,
};
use crate::scheme::registry::OutputContract;
use std::any::Any;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorExecutionError {
    pub code: String,
    pub diagnostic: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OperatorOutcome {
    Completed {
        output: StageOutput,
        measurements: Vec<Measurement>,
        defects: Vec<Defect>,
        visualization: Visualization,
    },
    Failed(OperatorExecutionError),
    Cancelled,
}

/// A statically bound prior output. The execution context exposes no arbitrary stage lookup.
#[derive(Clone, Debug)]
pub struct BoundPriorOutput {
    pub input_id: String,
    pub output: Arc<StageOutput>,
}

/// Restricted task provider capability. Its erased method accepts only requests created from typed keys.
pub trait ArtifactProvider {
    #[doc(hidden)]
    fn request_erased(
        &mut self,
        _request: ErasedArtifactRequest,
        _wrapper_error_code: &str,
    ) -> ErasedArtifactOutcome {
        panic!("artifact requests are unavailable")
    }
}

impl dyn ArtifactProvider + '_ {
    pub fn request<T: Any + Send + Sync>(
        &mut self,
        key: &ArtifactKey<T>,
        wrapper_error_code: &str,
    ) -> DerivedArtifactOutcome<T> {
        match self.request_erased(ErasedArtifactRequest::typed(key), wrapper_error_code) {
            ErasedArtifactOutcome::Completed(value) => DerivedArtifactOutcome::Completed(
                value
                    .downcast::<T>()
                    .expect("provider returned the wrong Rust artifact type"),
            ),
            ErasedArtifactOutcome::Failed(error) => DerivedArtifactOutcome::Failed(error),
            ErasedArtifactOutcome::Cancelled => DerivedArtifactOutcome::Cancelled,
        }
    }
}

pub struct OperatorExecutionContext<'a> {
    /// The stage currently invoking the operator; used to attribute emitted values.
    pub stage_id: &'a StageId,
    pub frame: Option<&'a Frame>,
    pub prior_outputs: &'a [BoundPriorOutput],
    pub artifacts: &'a mut dyn ArtifactProvider,
    pub cancellation: &'a CancellationObserver,
}

pub trait ExecutableOperator: Send + Sync {
    fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome;
}

/// Panics on an operator implementation bug before an output enters accumulated context.
pub fn assert_output_contract(output: &StageOutput, contract: &OutputContract) {
    assert_eq!(
        output.output_type, contract.stage_output_type,
        "operator returned the wrong nominal StageOutput type"
    );
    assert_eq!(
        output.fields.len(),
        contract.stage_output_fields.len(),
        "operator returned the wrong StageOutput field count"
    );
    for (actual, expected) in output.fields.iter().zip(&contract.stage_output_fields) {
        assert_eq!(
            actual.field_id, expected.field_id,
            "operator returned StageOutput fields in the wrong order"
        );
        let actual_type = match actual.value {
            StageOutputValue::Bool(_) => crate::scheme::ExpressionType::Bool,
            StageOutputValue::Int64(_) => crate::scheme::ExpressionType::Int64,
            StageOutputValue::Float64(_) => crate::scheme::ExpressionType::Float64,
            StageOutputValue::String(_) => crate::scheme::ExpressionType::String,
        };
        assert_eq!(
            actual_type, expected.value_type,
            "operator returned a StageOutput field with the wrong value type"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::StageOutputFieldId;
    use crate::inspection::result::StageOutputField;
    use crate::scheme::registry::{StageOutputFieldDescriptor, StageOutputType};

    fn contract() -> OutputContract {
        OutputContract {
            stage_output_type: StageOutputType("test.output.v1".into()),
            stage_output_fields: vec![StageOutputFieldDescriptor {
                field_id: StageOutputFieldId::new("matched").unwrap(),
                value_type: crate::scheme::ExpressionType::Bool,
            }],
            decision_fields: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: vec![],
        }
    }

    #[test]
    fn valid_output_is_accepted() {
        let output = StageOutput {
            output_type: StageOutputType("test.output.v1".into()),
            fields: vec![StageOutputField {
                field_id: StageOutputFieldId::new("matched").unwrap(),
                value: StageOutputValue::Bool(true),
            }],
        };
        assert_output_contract(&output, &contract());
    }

    #[test]
    #[should_panic(expected = "wrong order")]
    fn wrong_field_is_a_contract_panic() {
        let output = StageOutput {
            output_type: StageOutputType("test.output.v1".into()),
            fields: vec![StageOutputField {
                field_id: StageOutputFieldId::new("other").unwrap(),
                value: StageOutputValue::Bool(true),
            }],
        };
        assert_output_contract(&output, &contract());
    }
}
