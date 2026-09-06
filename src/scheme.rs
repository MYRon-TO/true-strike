//! Scheme runtime boundary with compatibility exports for the configuration domain.

pub mod codec {
    #[cfg(test)]
    pub(crate) use crate::domain::id::OperatorId;
    #[cfg(test)]
    pub(crate) use crate::scheme_config::OperatorConfigRegistry;
    #[cfg(test)]
    pub(crate) use crate::scheme_config::codec::parameter;
    pub use crate::scheme_config::codec::*;
    #[cfg(test)]
    #[path = "codec_tests.rs"]
    mod tests;
}
pub mod error {
    pub use crate::scheme_config::error::*;
}
pub mod expression {
    pub use crate::scheme_config::expression::*;
}
pub mod model {
    pub use crate::scheme_config::model::*;
}
pub mod mutation {
    pub use crate::scheme_config::mutation::*;
}
pub(crate) mod storage {
    pub(crate) use crate::scheme_config::storage::*;
}
pub mod validation {
    pub use crate::scheme_config::validation::*;
}

pub mod editor_catalog;
pub mod manager;
pub mod operators;
pub mod plan {
    pub use crate::inspection_plan::*;
}
pub mod registry {
    pub use crate::builtin_operators::registry::*;
}

pub use crate::execution_contracts::descriptor::{FloatBound, ParameterField, ParameterSchema};
pub use crate::scheme_config::error::*;
pub use crate::scheme_config::expression::*;
pub use crate::scheme_config::model::*;
pub use crate::scheme_config::{
    ConfigDecodeError, OperatorConfigDescriptor, OperatorConfigRegistry, OperatorDescriptorCatalog,
    ParameterContract, ParameterValidationError, ParameterValidationRule, apply_draft_mutation,
    decode, encode, validate_config,
};
pub use editor_catalog::{OperatorEditorCatalog, OperatorEditorDecisionField, OperatorEditorEntry};
pub use manager::{LoadedEditScheme, LoadedProductionScheme, SchemeManager};
pub use operators::color_mean_match::{
    ColorMeanMatchExecutable, ColorMeanMatchParameters, HsvTarget, HsvTolerance, NormalizedRoi,
};
pub use plan::{
    BoundArtifactKey, BoundDecisionField, BoundPriorOutput, ExecutableDecisionRule,
    ExecutableExpression, ExecutableStage, InspectionPlan, build_inspection_plan,
};
pub use registry::{
    ArtifactType, BuildContract, CancellationContract, CancellationObservationMode,
    DecisionFieldDescriptor, DefectDescriptor, DerivedArtifactRequirement, ExecutionContract,
    ExecutionErrorDescriptor, FrameAccess, InputContract, MeasurementDescriptor,
    OperatorDescriptor, OperatorRegistry, OutputContract, ParameterErrorDescriptor,
    PriorOutputInputDescriptor, StageOutputFieldDescriptor, StageOutputType,
    VisualizationDescriptor,
};
