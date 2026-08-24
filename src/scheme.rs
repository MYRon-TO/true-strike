//! Scheme Manager's declarative configuration-domain boundary.

pub mod codec;
pub mod error;
pub mod expression;
pub mod manager;
pub mod model;
pub mod mutation;
pub mod operators;
pub mod plan;
pub mod registry;
pub(crate) mod storage;
pub mod validation;

pub use codec::{ConfigDecodeError, decode, encode};
pub use editor_catalog::{OperatorEditorCatalog, OperatorEditorDecisionField, OperatorEditorEntry};
pub use error::{
    AppCommandError, ConfigLoadPhase, ConfigLocation, ConfigSavePhase, DecisionRuleLocation,
    ExpressionCheckError, ExpressionErrorCode, ExpressionPath, ExpressionPathSegment,
    ParameterPath, ParameterPathSegment, StageLocation,
};
pub use expression::{
    ExpressionTypeEnvironment, FieldCheck, ReferenceTypeError, check_expression,
    check_expression_fields,
};
pub use manager::{LoadedEditScheme, LoadedProductionScheme, SchemeManager};
pub use model::{
    ComparisonOperator, DecisionRule, DraftMutation, Expression, ExpressionType, ExpressionValue,
    FiniteF64, InspectionSchemeConfig, ParameterValue, StageConfig,
};
pub use mutation::apply_draft_mutation;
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
    ExecutionErrorDescriptor, FloatBound, FrameAccess, InputContract, MeasurementDescriptor,
    OperatorConfigDescriptor, OperatorConfigRegistry, OperatorDescriptor, OperatorRegistry,
    OutputContract, ParameterContract, ParameterErrorDescriptor, ParameterField, ParameterSchema,
    ParameterValidationError, ParameterValidationRule, PriorOutputInputDescriptor,
    StageOutputFieldDescriptor, StageOutputType, VisualizationDescriptor,
};
pub use validation::validate_config;

pub mod editor_catalog;
