//! Runtime-neutral declarative descriptor values.

use crate::domain::id::ParameterFieldId;

use super::{ExpressionType, FiniteF64, StageOutputType};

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

// Keep the existing execution descriptor types source-compatible while providing
// the explicit low-level descriptor namespace.
pub use super::{
    ArtifactType, CancellationContract, CancellationObservationMode, DecisionFieldDescriptor,
    DefectDescriptor, DerivedArtifactDescriptor, DerivedArtifactRequirement, ExecutionContract,
    ExecutionErrorDescriptor, FrameAccess, InputContract, MeasurementDescriptor, OutputContract,
    PriorOutputInputDescriptor, StageOutputFieldDescriptor, VisualizationCoordinateSystem,
    VisualizationDescriptor, VisualizationGeometryKind, VisualizationSemantic,
};
