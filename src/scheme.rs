//! Scheme Manager's declarative configuration-domain boundary.

pub mod codec;
pub mod error;
pub mod expression;
pub mod model;

pub use codec::{ConfigDecodeError, decode};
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
    ComparisonOperator, DecisionRule, Expression, ExpressionType, ExpressionValue, FiniteF64,
    InspectionSchemeConfig, ParameterValue, StageConfig,
};
