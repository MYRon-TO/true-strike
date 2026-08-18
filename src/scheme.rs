//! Scheme Manager's declarative configuration-domain boundary.

pub mod codec;
pub mod error;
pub mod expression;
pub mod model;
pub mod mutation;
pub mod registry;
pub mod validation;

pub use codec::{ConfigDecodeError, decode, encode};
pub use error::{
    AppCommandError, ConfigLoadPhase, ConfigLocation, ConfigSavePhase, DecisionRuleLocation,
    ExpressionCheckError, ExpressionErrorCode, ExpressionPath, ExpressionPathSegment,
    ParameterPath, ParameterPathSegment, StageLocation,
};
pub use expression::{
    ExpressionTypeEnvironment, FieldCheck, ReferenceTypeError, check_expression,
    check_expression_fields,
};
pub use model::{
    ComparisonOperator, DecisionRule, DraftMutation, Expression, ExpressionType, ExpressionValue,
    FiniteF64, InspectionSchemeConfig, ParameterValue, StageConfig,
};
pub use mutation::apply_draft_mutation;
pub use registry::{
    DecisionFieldDescriptor, FloatBound, OperatorConfigDescriptor, OperatorConfigRegistry,
    ParameterContract, ParameterField, ParameterSchema, ParameterValidationError,
    ParameterValidationRule, StageOutputFieldDescriptor, StageOutputType,
};
pub use validation::validate_config;
