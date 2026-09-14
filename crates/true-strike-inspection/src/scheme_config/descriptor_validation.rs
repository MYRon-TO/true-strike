//! Schema-level parameter validation: type, range, shape, and reference checks.

use super::*;

pub(crate) fn collect_schema_error_probes(
    operator_id: &OperatorId,
    schema: &ParameterSchema,
    path: ParameterPath,
    probes: &mut Vec<ParameterValidationError>,
) {
    let probe = |path: ParameterPath, suffix: &str| {
        invalid(
            operator_id,
            path,
            suffix,
            "schema mapper initialization probe",
        )
    };
    probes.push(probe(path.clone(), "invalid_type"));
    match schema {
        ParameterSchema::Bool => {}
        ParameterSchema::Int64 { minimum, maximum } => {
            if minimum.is_some() || maximum.is_some() {
                probes.push(probe(path, "out_of_range"));
            }
        }
        ParameterSchema::Float64 { minimum, maximum } => {
            if minimum.is_some() || maximum.is_some() {
                probes.push(probe(path, "out_of_range"));
            }
        }
        ParameterSchema::String { .. } => probes.push(probe(path, "invalid_length")),
        ParameterSchema::Enum { .. } => probes.push(probe(path, "invalid_enum")),
        ParameterSchema::Object { fields } => {
            for field in fields {
                let field_path = path
                    .clone()
                    .with(ParameterPathSegment::Field(field.field_id.clone()));
                if field.required {
                    probes.push(probe(field_path.clone(), "missing_field"));
                }
                collect_schema_error_probes(operator_id, &field.schema, field_path, probes);
            }
            probes.push(probe(path, "unknown_field"));
        }
        ParameterSchema::Array { item_schema, .. } => {
            probes.push(probe(path.clone(), "invalid_length"));
            let item_path = path.with_index(0).expect("zero index must fit u64");
            collect_schema_error_probes(operator_id, item_schema, item_path, probes);
        }
        ParameterSchema::StageOutputReference { .. } => {
            probes.push(probe(
                path.clone().with(ParameterPathSegment::ReferenceStageId),
                "missing_field",
            ));
            probes.push(probe(
                path.clone().with(ParameterPathSegment::ReferenceStageId),
                "invalid_reference",
            ));
            probes.push(probe(
                path.clone().with(ParameterPathSegment::ReferenceFieldId),
                "missing_field",
            ));
            probes.push(probe(
                path.clone().with(ParameterPathSegment::ReferenceFieldId),
                "invalid_reference",
            ));
            probes.push(probe(path, "unknown_field"));
        }
    }
}

pub(crate) fn schema_at_path<'a>(
    mut schema: &'a ParameterSchema,
    path: &ParameterPath,
) -> Option<&'a ParameterSchema> {
    for segment in &path.segments {
        match (schema, segment) {
            (ParameterSchema::Object { fields }, ParameterPathSegment::Field(id)) => {
                schema = &fields.iter().find(|field| &field.field_id == id)?.schema;
            }
            (ParameterSchema::Array { item_schema, .. }, ParameterPathSegment::Index(_)) => {
                schema = item_schema
            }
            (
                ParameterSchema::StageOutputReference { .. },
                ParameterPathSegment::ReferenceStageId | ParameterPathSegment::ReferenceFieldId,
            ) => {}
            _ => return None,
        }
    }
    Some(schema)
}

pub(crate) fn validate_parameters(
    operator_id: &OperatorId,
    contract: &ParameterContract,
    value: &ParameterValue,
) -> Result<(), ParameterValidationError> {
    if let Err(error) = validate_schema(operator_id, &contract.schema, value, ParameterPath::root())
    {
        return Err(match contract.schema_error_mapper {
            Some(mapper) => mapper(error),
            None => error,
        });
    }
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
