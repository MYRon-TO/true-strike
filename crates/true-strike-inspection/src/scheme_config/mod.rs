//! Declarative scheme configuration domain.

pub mod codec;
pub mod descriptor;
pub mod error;
pub mod expression;
pub mod model;
pub mod mutation;
#[doc(hidden)]
pub mod storage;
pub mod validation;

pub use codec::{ConfigDecodeError, decode, encode};
pub use descriptor::{
    OperatorAuthoringCapability, OperatorConfigDescriptor, OperatorConfigRegistry,
    OperatorDescriptorCatalog, OperatorEditorCapability, ParameterContract,
    ParameterValidationError, ParameterValidationRule,
};
pub use error::*;
pub use expression::*;
pub use model::*;
pub use mutation::apply_draft_mutation;
pub use validation::{validate_channel, validate_config};

pub use crate::execution_contracts::descriptor::{FloatBound, ParameterField, ParameterSchema};
