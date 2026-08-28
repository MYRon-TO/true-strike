//! Read-only operator contracts used by configuration validation.

use crate::domain::id::{
    DecisionFieldId, OperatorId, ParameterFieldId, StageId, StageOutputFieldId,
};
use crate::inspection::artifact::{ArtifactKind, DerivedArtifactDescriptor};
use crate::inspection::result::{
    MAX_PIXEL_POINT_SET_ELEMENTS, VisualizationCoordinateSystem, VisualizationGeometryKind,
    VisualizationSemantic,
};

use super::error::{ParameterPath, ParameterPathSegment};
use super::model::{ExpressionType, FiniteF64, ParameterValue};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StageOutputType(pub String);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatBound {
    pub value: FiniteF64,
    pub inclusive: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParameterSchema {
    Bool,
    Int64 {
        minimum: Option<i64>,
        maximum: Option<i64>,
    },
    Float64 {
        minimum: Option<FloatBound>,
        maximum: Option<FloatBound>,
    },
    String {
        min_length: usize,
        max_length: usize,
    },
    Enum {
        variants: Vec<String>,
    },
    Object {
        fields: Vec<ParameterField>,
    },
    Array {
        item_schema: Box<ParameterSchema>,
        min_items: usize,
        max_items: usize,
    },
    StageOutputReference {
        expected_stage_output_type: StageOutputType,
        expected_field_type: ExpressionType,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParameterField {
    pub field_id: ParameterFieldId,
    pub required: bool,
    pub schema: ParameterSchema,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParameterValidationError {
    pub path: ParameterPath,
    pub code: String,
    pub diagnostic: String,
}

pub type ParameterValidationRule = fn(&ParameterValue) -> Result<(), ParameterValidationError>;
pub type SchemaErrorMapper = fn(ParameterValidationError) -> ParameterValidationError;

#[derive(Clone, Debug)]
pub struct ParameterContract {
    pub schema: ParameterSchema,
    pub schema_error_mapper: Option<SchemaErrorMapper>,
    pub validation_rules: Vec<ParameterValidationRule>,
}

impl PartialEq for ParameterContract {
    fn eq(&self, other: &Self) -> bool {
        self.schema == other.schema
            && match (self.schema_error_mapper, other.schema_error_mapper) {
                (Some(left), Some(right)) => std::ptr::fn_addr_eq(left, right),
                (None, None) => true,
                _ => false,
            }
            && self.validation_rules.len() == other.validation_rules.len()
            && self
                .validation_rules
                .iter()
                .zip(&other.validation_rules)
                .all(|(left, right)| std::ptr::fn_addr_eq(*left, *right))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionFieldDescriptor {
    pub field_id: DecisionFieldId,
    pub output_field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StageOutputFieldDescriptor {
    pub field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OperatorConfigDescriptor {
    pub operator_id: OperatorId,
    pub parameter_contract: ParameterContract,
    pub stage_output_type: StageOutputType,
    pub stage_output_fields: Vec<StageOutputFieldDescriptor>,
    pub decision_fields: Vec<DecisionFieldDescriptor>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParameterErrorDescriptor {
    pub code: String,
    pub path: ParameterPath,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameAccess {
    None,
    Required,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriorOutputInputDescriptor {
    pub input_id: String,
    pub expected_stage_output_type: StageOutputType,
    pub binding_parameter_path: ParameterPath,
    pub required: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum ArtifactType {
    Bool,
    Int64,
    Float64,
    String,
    Bytes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DerivedArtifactRequirement {
    pub artifact_kind: String,
    pub parameter_bindings: Vec<ParameterPath>,
    pub expected_type: ArtifactType,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InputContract {
    pub frame_access: FrameAccess,
    pub prior_outputs: Vec<PriorOutputInputDescriptor>,
    pub derived_artifacts: Vec<DerivedArtifactRequirement>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeasurementDescriptor {
    pub field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
    pub unit: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefectDescriptor {
    pub defect_type: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VisualizationDescriptor {
    pub semantic: VisualizationSemantic,
    pub geometry_kind: VisualizationGeometryKind,
    pub coordinate_system: VisualizationCoordinateSystem,
    pub max_elements: usize,
}

impl VisualizationDescriptor {
    pub const MAX_POINT_ELEMENTS: usize = MAX_PIXEL_POINT_SET_ELEMENTS;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputContract {
    pub stage_output_type: StageOutputType,
    pub stage_output_fields: Vec<StageOutputFieldDescriptor>,
    pub decision_fields: Vec<DecisionFieldDescriptor>,
    pub measurements: Vec<MeasurementDescriptor>,
    pub defects: Vec<DefectDescriptor>,
    pub visualization: Vec<VisualizationDescriptor>,
}

pub type OperatorBuilder =
    fn(&ParameterValue) -> std::sync::Arc<dyn crate::inspection::operator::ExecutableOperator>;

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionErrorDescriptor {
    pub code: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionContract {
    pub error_codes: Vec<ExecutionErrorDescriptor>,
    pub determinism_contract: String,
    pub resource_contract: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancellationObservationMode {
    BoundedByWholeInvocation,
    Cooperative,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CancellationContract {
    pub observation_mode: CancellationObservationMode,
    pub checkpoints: Vec<String>,
    pub max_work_between_checkpoints: String,
    pub max_cancel_latency: std::time::Duration,
    pub cleanup_contract: String,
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
    pub editor_display_name: String,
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
    pub fn formal() -> Self {
        Self::new(
            vec![
                crate::scheme::operators::color_mean_match::descriptor(),
                crate::scheme::operators::shape_template_match::descriptor(),
            ],
            crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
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
}

pub trait OperatorConfigRegistry {
    fn get(&self, operator_id: &OperatorId) -> Option<&OperatorConfigDescriptor>;
}

mod validation;

pub(crate) use validation::validate_parameters;

#[cfg(test)]
#[path = "registry_tests/mod.rs"]
mod tests;
