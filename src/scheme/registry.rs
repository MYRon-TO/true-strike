//! Read-only operator contracts used by configuration validation.

use crate::domain::id::{
    DecisionFieldId, OperatorId, ParameterFieldId, StageId, StageOutputFieldId,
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

#[derive(Clone, Debug, PartialEq)]
pub struct ParameterContract {
    pub schema: ParameterSchema,
    pub validation_rules: Vec<ParameterValidationRule>,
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

pub trait OperatorConfigRegistry {
    fn get(&self, operator_id: &OperatorId) -> Option<&OperatorConfigDescriptor>;
}

pub(crate) fn validate_parameters(
    operator_id: &OperatorId,
    contract: &ParameterContract,
    value: &ParameterValue,
) -> Result<(), ParameterValidationError> {
    validate_schema(operator_id, &contract.schema, value, ParameterPath::root())?;
    for rule in &contract.validation_rules {
        rule(value)?;
    }
    Ok(())
}

fn invalid(
    operator_id: &OperatorId,
    path: ParameterPath,
    suffix: &str,
    diagnostic: &str,
) -> ParameterValidationError {
    ParameterValidationError {
        path,
        code: format!("operator.{}.parameter.{suffix}", operator_id.as_str()),
        diagnostic: diagnostic.into(),
    }
}

fn validate_schema(
    operator_id: &OperatorId,
    schema: &ParameterSchema,
    value: &ParameterValue,
    path: ParameterPath,
) -> Result<(), ParameterValidationError> {
    match (schema, value) {
        (ParameterSchema::Bool, ParameterValue::Bool(_)) => Ok(()),
        (ParameterSchema::Int64 { minimum, maximum }, ParameterValue::Int64(value)) => {
            if minimum.is_some_and(|minimum| *value < minimum)
                || maximum.is_some_and(|maximum| *value > maximum)
            {
                Err(invalid(
                    operator_id,
                    path,
                    "out_of_range",
                    "Int64 parameter is outside its allowed range",
                ))
            } else {
                Ok(())
            }
        }
        (ParameterSchema::Float64 { minimum, maximum }, ParameterValue::Float64(value)) => {
            let value = value.get();
            let below = minimum
                .is_some_and(|b| value < b.value.get() || (!b.inclusive && value == b.value.get()));
            let above = maximum
                .is_some_and(|b| value > b.value.get() || (!b.inclusive && value == b.value.get()));
            if below || above {
                Err(invalid(
                    operator_id,
                    path,
                    "out_of_range",
                    "Float64 parameter is outside its allowed range",
                ))
            } else {
                Ok(())
            }
        }
        (
            ParameterSchema::String {
                min_length,
                max_length,
            },
            ParameterValue::String(value),
        ) => {
            if !(*min_length..=*max_length).contains(&value.chars().count()) {
                Err(invalid(
                    operator_id,
                    path,
                    "invalid_length",
                    "string parameter has an invalid length",
                ))
            } else {
                Ok(())
            }
        }
        (ParameterSchema::Enum { variants }, ParameterValue::String(value)) => {
            if variants.iter().any(|variant| variant == value) {
                Ok(())
            } else {
                Err(invalid(
                    operator_id,
                    path,
                    "invalid_enum",
                    "enum parameter is not an allowed variant",
                ))
            }
        }
        (ParameterSchema::Object { fields }, ParameterValue::Object(values)) => {
            for field in fields {
                let field_path = path
                    .clone()
                    .with(ParameterPathSegment::Field(field.field_id.clone()));
                match values
                    .iter()
                    .find(|(name, _)| name == field.field_id.as_str())
                {
                    Some((_, value)) => {
                        validate_schema(operator_id, &field.schema, value, field_path)?
                    }
                    None if field.required => {
                        return Err(invalid(
                            operator_id,
                            field_path,
                            "missing_field",
                            "required parameter field is missing",
                        ));
                    }
                    None => {}
                }
            }
            for (name, _) in values {
                if !fields.iter().any(|field| field.field_id.as_str() == name) {
                    return Err(invalid(
                        operator_id,
                        path,
                        "unknown_field",
                        "parameter object contains an undeclared field",
                    ));
                }
            }
            Ok(())
        }
        (
            ParameterSchema::Array {
                item_schema,
                min_items,
                max_items,
            },
            ParameterValue::Array(values),
        ) => {
            if !(*min_items..=*max_items).contains(&values.len()) {
                return Err(invalid(
                    operator_id,
                    path,
                    "invalid_length",
                    "array parameter has an invalid length",
                ));
            }
            for (index, value) in values.iter().enumerate() {
                let item_path = path
                    .clone()
                    .with_index(index)
                    .expect("usize index must fit u64");
                validate_schema(operator_id, item_schema, value, item_path)?;
            }
            Ok(())
        }
        (ParameterSchema::StageOutputReference { .. }, ParameterValue::Object(values)) => {
            validate_reference_shape(operator_id, values, path)
        }
        _ => Err(invalid(
            operator_id,
            path,
            "invalid_type",
            "parameter value has the wrong type",
        )),
    }
}

fn validate_reference_shape(
    operator_id: &OperatorId,
    values: &[(String, ParameterValue)],
    path: ParameterPath,
) -> Result<(), ParameterValidationError> {
    for (name, segment) in [
        ("stage_id", ParameterPathSegment::ReferenceStageId),
        ("field_id", ParameterPathSegment::ReferenceFieldId),
    ] {
        let member_path = path.clone().with(segment.clone());
        match values.iter().find(|(key, _)| key == name) {
            Some((_, ParameterValue::String(value)))
                if match segment {
                    ParameterPathSegment::ReferenceStageId => StageId::new(value).is_ok(),
                    ParameterPathSegment::ReferenceFieldId => {
                        StageOutputFieldId::new(value).is_ok()
                    }
                    _ => unreachable!("closed reference member paths"),
                } => {}
            Some(_) => {
                return Err(invalid(
                    operator_id,
                    member_path,
                    "invalid_reference",
                    "reference member is not a valid identifier string",
                ));
            }
            None => {
                return Err(invalid(
                    operator_id,
                    member_path,
                    "missing_field",
                    "reference member is missing",
                ));
            }
        }
    }
    if values
        .iter()
        .any(|(name, _)| name != "stage_id" && name != "field_id")
    {
        return Err(invalid(
            operator_id,
            path,
            "unknown_field",
            "reference contains an undeclared field",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: &str) -> ParameterFieldId {
        ParameterFieldId::new(value).unwrap()
    }
    fn operator() -> OperatorId {
        OperatorId::new("test").unwrap()
    }

    #[test]
    fn object_declaration_order_and_array_index_determine_first_error() {
        let schema = ParameterSchema::Object {
            fields: vec![
                ParameterField {
                    field_id: id("first"),
                    required: true,
                    schema: ParameterSchema::Bool,
                },
                ParameterField {
                    field_id: id("items"),
                    required: true,
                    schema: ParameterSchema::Array {
                        item_schema: Box::new(ParameterSchema::Int64 {
                            minimum: Some(0),
                            maximum: None,
                        }),
                        min_items: 1,
                        max_items: 2,
                    },
                },
            ],
        };
        let value = ParameterValue::Object(vec![(
            "items".into(),
            ParameterValue::Array(vec![ParameterValue::Int64(-1)]),
        )]);
        let error = validate_parameters(
            &operator(),
            &ParameterContract {
                schema,
                validation_rules: vec![],
            },
            &value,
        )
        .unwrap_err();
        assert_eq!(error.code, "operator.test.parameter.missing_field");
        assert_eq!(
            error.path.segments,
            vec![ParameterPathSegment::Field(id("first"))]
        );
    }

    #[test]
    fn null_conversion_unknown_fields_and_bad_references_are_rejected() {
        let contract = ParameterContract {
            schema: ParameterSchema::Bool,
            validation_rules: vec![],
        };
        assert!(validate_parameters(&operator(), &contract, &ParameterValue::Null).is_err());
        assert!(validate_parameters(&operator(), &contract, &ParameterValue::Int64(1)).is_err());
        let reference = ParameterContract {
            schema: ParameterSchema::StageOutputReference {
                expected_stage_output_type: StageOutputType("x".into()),
                expected_field_type: ExpressionType::Bool,
            },
            validation_rules: vec![],
        };
        let error = validate_parameters(
            &operator(),
            &reference,
            &ParameterValue::Object(vec![(
                "stage_id".into(),
                ParameterValue::String("bad id".into()),
            )]),
        )
        .unwrap_err();
        assert_eq!(
            error.path.segments,
            vec![ParameterPathSegment::ReferenceStageId]
        );
        let error = validate_parameters(
            &operator(),
            &reference,
            &ParameterValue::Object(vec![
                (
                    "stage_id".into(),
                    ParameterValue::String("valid_stage".into()),
                ),
                (
                    "field_id".into(),
                    ParameterValue::String("bad field".into()),
                ),
            ]),
        )
        .unwrap_err();
        assert_eq!(
            error.path.segments,
            vec![ParameterPathSegment::ReferenceFieldId]
        );
    }
}
