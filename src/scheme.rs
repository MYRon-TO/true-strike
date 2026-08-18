//! Scheme Manager's declarative configuration-domain boundary.

pub mod error;
pub mod model;

pub use error::{
    AppCommandError, ConfigLoadPhase, ConfigLocation, ConfigSavePhase, DecisionRuleLocation,
    ExpressionPath, ExpressionPathSegment, ParameterPath, ParameterPathSegment, StageLocation,
};
pub use model::{
    ComparisonOperator, DecisionRule, Expression, ExpressionType, ExpressionValue, FiniteF64,
    InspectionSchemeConfig, ParameterValue, StageConfig,
};
