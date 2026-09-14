//! Read-only operator contracts used by configuration validation.

use crate::domain::id::OperatorId;
#[cfg(test)]
use crate::domain::id::{ParameterFieldId, StageOutputFieldId};
use crate::execution_contracts::{ArtifactKind, DerivedArtifactDescriptor};

use crate::scheme_config::error::ParameterPath;
#[cfg(test)]
use crate::scheme_config::error::ParameterPathSegment;
use crate::scheme_config::model::ParameterValue;

pub use crate::execution_contracts::descriptor::{FloatBound, ParameterField, ParameterSchema};
pub use crate::execution_contracts::{
    ArtifactType, CancellationContract, CancellationObservationMode, DecisionFieldDescriptor,
    DefectDescriptor, DerivedArtifactRequirement, ExecutionContract, ExecutionErrorDescriptor,
    ExpressionType, FrameAccess, InputContract, MeasurementDescriptor, OutputContract,
    PriorOutputInputDescriptor, StageOutputFieldDescriptor, StageOutputType,
    VisualizationCoordinateSystem, VisualizationDescriptor, VisualizationGeometryKind,
    VisualizationSemantic,
};
pub(crate) use crate::scheme_config::descriptor::validate_parameters;
pub use crate::scheme_config::descriptor::{
    OperatorConfigDescriptor, OperatorConfigRegistry, OperatorDescriptorCatalog, ParameterContract,
    ParameterValidationError, ParameterValidationRule, SchemaErrorMapper,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParameterErrorDescriptor {
    pub code: String,
    pub path: ParameterPath,
}

pub type OperatorBuilder =
    fn(&ParameterValue) -> std::sync::Arc<dyn crate::execution_contracts::ExecutableOperator>;

#[derive(Clone)]
pub struct BuildContract {
    pub typed_parameter_type: &'static str,
    pub executable_operator_type: &'static str,
    pub builder: OperatorBuilder,
    pub postconditions: &'static str,
}

impl std::fmt::Debug for BuildContract {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BuildContract")
            .field("typed_parameter_type", &self.typed_parameter_type)
            .field("executable_operator_type", &self.executable_operator_type)
            .field("postconditions", &self.postconditions)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct OperatorDescriptor {
    pub config: OperatorConfigDescriptor,
    pub input_contract: InputContract,
    pub output_contract: OutputContract,
    pub build_contract: BuildContract,
    pub execution_contract: ExecutionContract,
    pub cancellation_contract: CancellationContract,
    pub parameter_error_codes: Vec<ParameterErrorDescriptor>,
    pub artifact_error_codes: Vec<String>,
}

/// Immutable after construction; intentionally has no mutation API.
#[derive(Debug)]
pub struct OperatorRegistry {
    descriptors: Vec<OperatorDescriptor>,
    artifact_descriptors: Vec<DerivedArtifactDescriptor>,
}

impl OperatorRegistry {
    pub const CORE_CANCELLATION_MARGIN: std::time::Duration = std::time::Duration::from_millis(200);

    pub fn new(
        descriptors: Vec<OperatorDescriptor>,
        cancellation_grace_period: std::time::Duration,
    ) -> Self {
        Self::new_with_artifacts(descriptors, vec![], cancellation_grace_period)
    }

    pub fn new_with_artifacts(
        descriptors: Vec<OperatorDescriptor>,
        artifact_descriptors: Vec<DerivedArtifactDescriptor>,
        cancellation_grace_period: std::time::Duration,
    ) -> Self {
        validation::validate_artifact_descriptors(&artifact_descriptors, cancellation_grace_period);
        validation::validate_descriptors(
            &descriptors,
            &artifact_descriptors,
            cancellation_grace_period,
        );
        Self {
            descriptors,
            artifact_descriptors,
        }
    }

    /// Builds the immutable formal registry containing all qualified operators.
    #[must_use]
    pub fn formal(cancellation_grace_period: std::time::Duration) -> Self {
        Self::new(
            vec![
                crate::builtin_operators::color_mean_match::descriptor(),
                crate::builtin_operators::shape_template_match::descriptor(),
            ],
            cancellation_grace_period,
        )
    }

    pub fn descriptor(&self, operator_id: &OperatorId) -> Option<&OperatorDescriptor> {
        self.descriptors
            .iter()
            .find(|descriptor| &descriptor.config.operator_id == operator_id)
    }

    pub fn descriptors(&self) -> impl ExactSizeIterator<Item = &OperatorDescriptor> {
        self.descriptors.iter()
    }

    pub fn artifact_descriptor(
        &self,
        artifact_kind: &ArtifactKind,
    ) -> Option<&DerivedArtifactDescriptor> {
        self.artifact_descriptors
            .iter()
            .find(|descriptor| &descriptor.artifact_kind == artifact_kind)
    }

    pub fn artifact_descriptors(
        &self,
    ) -> impl ExactSizeIterator<Item = &DerivedArtifactDescriptor> {
        self.artifact_descriptors.iter()
    }
}

impl OperatorConfigRegistry for OperatorRegistry {
    fn get(&self, operator_id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        self.descriptor(operator_id)
            .map(|descriptor| &descriptor.config)
    }

    fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_> {
        Box::new(self.descriptors.iter().map(|descriptor| &descriptor.config))
    }
}

mod validation;

#[cfg(test)]
#[path = "registry_tests/mod.rs"]
mod tests;
