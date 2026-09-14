//! Configuration-only operator descriptors and read-only catalog.

use crate::domain::id::{OperatorId, StageId, StageOutputFieldId};
use crate::execution_contracts::StageOutputType;
pub use crate::execution_contracts::descriptor::ParameterSchema;
use crate::execution_contracts::descriptor::{DecisionFieldDescriptor, StageOutputFieldDescriptor};

use super::error::{ParameterPath, ParameterPathSegment};
use super::model::ParameterValue;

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperatorEditorCapability {
    ColorMeanMatch,
    ShapeTemplateMatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperatorAuthoringCapability {
    ColorTarget,
    ShapeTemplate,
}
#[derive(Clone, Debug, PartialEq)]
pub struct OperatorConfigDescriptor {
    pub operator_id: OperatorId,
    pub editor_display_name: String,
    pub editor_capability: Option<OperatorEditorCapability>,
    pub authoring_capability: Option<OperatorAuthoringCapability>,
    pub parameter_contract: ParameterContract,
    pub stage_output_type: StageOutputType,
    pub stage_output_fields: Vec<StageOutputFieldDescriptor>,
    pub decision_fields: Vec<DecisionFieldDescriptor>,
}

pub trait OperatorDescriptorCatalog {
    fn get(&self, operator_id: &OperatorId) -> Option<&OperatorConfigDescriptor>;
    fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_>;
}

pub use OperatorDescriptorCatalog as OperatorConfigRegistry;

#[path = "descriptor_validation.rs"]
mod validation;
pub(crate) use validation::{collect_schema_error_probes, schema_at_path, validate_parameters};
