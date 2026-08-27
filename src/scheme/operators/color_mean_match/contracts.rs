//! Contract construction for the color_mean_match operator.

use super::*;

pub(super) fn parameter_contract() -> ParameterContract {
    ParameterContract {
        schema: object_schema(vec![
            field(
                "roi",
                object_schema(vec![
                    float("x"),
                    float("y"),
                    float("width"),
                    float("height"),
                ]),
            ),
            field(
                "target",
                object_schema(vec![float("h_deg"), float("s"), float("v")]),
            ),
            field(
                "tolerance",
                object_schema(vec![float("h_deg"), float("s"), float("v")]),
            ),
        ]),
        schema_error_mapper: None,
        validation_rules: vec![validate_relations],
    }
}

pub(super) fn output_contract() -> OutputContract {
    let fields = [
        ("matched", ExpressionType::Bool),
        ("mean_r", ExpressionType::Float64),
        ("mean_g", ExpressionType::Float64),
        ("mean_b", ExpressionType::Float64),
        ("mean_h_deg", ExpressionType::Float64),
        ("mean_s", ExpressionType::Float64),
        ("mean_v", ExpressionType::Float64),
        ("delta_h_deg", ExpressionType::Float64),
        ("delta_s", ExpressionType::Float64),
        ("delta_v", ExpressionType::Float64),
        ("pixel_count", ExpressionType::Int64),
    ];
    let stage_output_fields = fields
        .iter()
        .map(|(name, value_type)| StageOutputFieldDescriptor {
            field_id: StageOutputFieldId::new(*name).unwrap(),
            value_type: *value_type,
        })
        .collect();
    let decision_fields = [
        "matched",
        "mean_h_deg",
        "mean_s",
        "mean_v",
        "delta_h_deg",
        "delta_s",
        "delta_v",
    ]
    .into_iter()
    .map(|name| DecisionFieldDescriptor {
        field_id: DecisionFieldId::new(name).unwrap(),
        output_field_id: StageOutputFieldId::new(name).unwrap(),
        value_type: if name == "matched" {
            ExpressionType::Bool
        } else {
            ExpressionType::Float64
        },
    })
    .collect();
    let measurements = [
        ("mean_r", "unitless"),
        ("mean_g", "unitless"),
        ("mean_b", "unitless"),
        ("mean_h_deg", "degrees"),
        ("mean_s", "unitless"),
        ("mean_v", "unitless"),
        ("delta_h_deg", "degrees"),
        ("delta_s", "unitless"),
        ("delta_v", "unitless"),
        ("pixel_count", "pixels"),
    ]
    .into_iter()
    .map(|(name, unit)| MeasurementDescriptor {
        field_id: StageOutputFieldId::new(name).unwrap(),
        value_type: if name == "pixel_count" {
            ExpressionType::Int64
        } else {
            ExpressionType::Float64
        },
        unit: unit.into(),
    })
    .collect();
    OutputContract {
        stage_output_type: StageOutputType(OUTPUT_TYPE.into()),
        stage_output_fields,
        decision_fields,
        measurements,
        defects: vec![],
        visualization: vec![],
    }
}

fn validate_relations(value: &ParameterValue) -> Result<(), ParameterValidationError> {
    let parameters = parse_validated(value);
    for (name, value) in [("x", parameters.roi.x), ("y", parameters.roi.y)] {
        if !(0.0..1.0).contains(&value) {
            return Err(error(&["roi", name], "roi_origin_out_of_range"));
        }
    }
    for (name, value) in [
        ("width", parameters.roi.width),
        ("height", parameters.roi.height),
    ] {
        if value <= 0.0 || value > 1.0 {
            return Err(error(&["roi", name], "roi_size_out_of_range"));
        }
    }
    let right = parameters.roi.x + parameters.roi.width;
    let bottom = parameters.roi.y + parameters.roi.height;
    if right > 1.0 || bottom > 1.0 {
        return Err(error(&["roi"], "roi_out_of_bounds"));
    }
    if right <= parameters.roi.x || bottom <= parameters.roi.y {
        return Err(error(&["roi"], "roi_unrepresentable"));
    }
    if !(0.0..360.0).contains(&parameters.target.h_deg) {
        return Err(error(&["target", "h_deg"], "target_h_out_of_range"));
    }
    for (name, value) in [("s", parameters.target.s), ("v", parameters.target.v)] {
        if !(0.0..=1.0).contains(&value) {
            return Err(error(&["target", name], "target_sv_out_of_range"));
        }
    }
    if !(0.0..=180.0).contains(&parameters.tolerance.h_deg) {
        return Err(error(&["tolerance", "h_deg"], "tolerance_h_out_of_range"));
    }
    for (name, value) in [("s", parameters.tolerance.s), ("v", parameters.tolerance.v)] {
        if !(0.0..=1.0).contains(&value) {
            return Err(error(&["tolerance", name], "tolerance_sv_out_of_range"));
        }
    }
    Ok(())
}

pub(super) fn operator_id() -> OperatorId {
    OperatorId::new(OPERATOR_ID).unwrap()
}
fn object_schema(fields: Vec<ParameterField>) -> ParameterSchema {
    ParameterSchema::Object { fields }
}
fn field(name: &str, schema: ParameterSchema) -> ParameterField {
    ParameterField {
        field_id: ParameterFieldId::new(name).unwrap(),
        required: true,
        schema,
    }
}
fn float(name: &str) -> ParameterField {
    field(
        name,
        ParameterSchema::Float64 {
            minimum: None,
            maximum: None,
        },
    )
}
pub(super) fn object(value: &ParameterValue) -> &[(String, ParameterValue)] {
    let ParameterValue::Object(value) = value else {
        panic!("validated parameter object expected")
    };
    value
}
pub(super) fn member<'a>(object: &'a [(String, ParameterValue)], name: &str) -> &'a ParameterValue {
    object
        .iter()
        .find_map(|(key, value)| (key == name).then_some(value))
        .expect("validated required field expected")
}
pub(super) fn number(object: &[(String, ParameterValue)], name: &str) -> f64 {
    let ParameterValue::Float64(value) = member(object, name) else {
        panic!("validated Float64 expected")
    };
    value.get()
}
fn error(path: &[&str], suffix: &str) -> ParameterValidationError {
    ParameterValidationError {
        path: path.iter().fold(ParameterPath::root(), |path, name| {
            path.with(ParameterPathSegment::Field(
                ParameterFieldId::new(*name).unwrap(),
            ))
        }),
        code: format!("{ERROR_PREFIX}{suffix}"),
        diagnostic: suffix.replace('_', " "),
    }
}
pub(super) fn parameter_error_descriptors() -> Vec<ParameterErrorDescriptor> {
    [
        "missing_field",
        "unknown_field",
        "invalid_type",
        "non_finite",
        "roi_origin_out_of_range",
        "roi_size_out_of_range",
        "roi_out_of_bounds",
        "roi_unrepresentable",
        "target_h_out_of_range",
        "target_sv_out_of_range",
        "tolerance_h_out_of_range",
        "tolerance_sv_out_of_range",
    ]
    .into_iter()
    .map(|suffix| ParameterErrorDescriptor {
        code: format!("{ERROR_PREFIX}{suffix}"),
        path: ParameterPath::root(),
    })
    .collect()
}
