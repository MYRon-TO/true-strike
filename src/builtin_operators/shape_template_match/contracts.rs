use crate::builtin_operators::registry::{
    DecisionFieldDescriptor, FloatBound, MeasurementDescriptor, OutputContract, ParameterContract,
    ParameterErrorDescriptor, ParameterField, ParameterSchema, ParameterValidationError,
    StageOutputFieldDescriptor, StageOutputType, VisualizationDescriptor,
};
use crate::domain::id::{DecisionFieldId, ParameterFieldId, StageOutputFieldId};
use crate::execution_contracts::FiniteF64;
use crate::execution_contracts::{
    VisualizationCoordinateSystem, VisualizationGeometryKind, VisualizationSemantic,
};
use crate::scheme_config::error::{ParameterPath, ParameterPathSegment};
use crate::scheme_config::model::ExpressionType;
use crate::shape::{matching, preprocess};

use super::{OPERATOR_ID, StrictParameterError, parse_strict};

pub(super) const FIELD_IDS: [&str; 10] = [
    "search_roi",
    "template",
    "low_threshold",
    "high_threshold",
    "maximum_translation_x_px",
    "maximum_translation_y_px",
    "maximum_rotation_deg",
    "maximum_match_distance",
    "minimum_edge_coverage",
    "maximum_missing_ratio",
];

pub fn parameter_contract() -> ParameterContract {
    ParameterContract {
        schema: object(vec![
            field("search_roi", roi_schema()),
            field("template", template_schema()),
            field(
                "low_threshold",
                int(0, i64::from(preprocess::MAX_GRADIENT_THRESHOLD)),
            ),
            field(
                "high_threshold",
                int(0, i64::from(preprocess::MAX_GRADIENT_THRESHOLD)),
            ),
            field(
                "maximum_translation_x_px",
                int(0, i64::from(matching::MAX_TRANSLATION_PX)),
            ),
            field(
                "maximum_translation_y_px",
                int(0, i64::from(matching::MAX_TRANSLATION_PX)),
            ),
            field(
                "maximum_rotation_deg",
                float(0.0, matching::MAX_ROTATION_DEG),
            ),
            field(
                "maximum_match_distance",
                float(0.0, matching::MAX_MATCH_DISTANCE_PX),
            ),
            field(
                "minimum_edge_coverage",
                float(0.0, matching::MAX_COVERAGE_RATIO),
            ),
            field(
                "maximum_missing_ratio",
                float(0.0, matching::MAX_COVERAGE_RATIO),
            ),
        ]),
        schema_error_mapper: Some(map_schema_error),
        validation_rules: vec![validate_relations],
    }
}

pub(super) fn output_contract() -> OutputContract {
    let stage_output_fields = [
        ("matched", ExpressionType::Bool),
        ("score", ExpressionType::Float64),
        ("translation_x", ExpressionType::Float64),
        ("translation_y", ExpressionType::Float64),
        ("rotation_deg", ExpressionType::Float64),
        ("edge_coverage", ExpressionType::Float64),
        ("missing_ratio", ExpressionType::Float64),
    ]
    .into_iter()
    .map(|(name, value_type)| StageOutputFieldDescriptor {
        field_id: StageOutputFieldId::new(name).unwrap(),
        value_type,
    })
    .collect();
    let decision_fields = [
        ("matched", ExpressionType::Bool),
        ("score", ExpressionType::Float64),
        ("edge_coverage", ExpressionType::Float64),
        ("missing_ratio", ExpressionType::Float64),
    ]
    .into_iter()
    .map(|(name, value_type)| DecisionFieldDescriptor {
        field_id: DecisionFieldId::new(name).unwrap(),
        output_field_id: StageOutputFieldId::new(name).unwrap(),
        value_type,
    })
    .collect();
    let measurements = [
        ("score", "unitless"),
        ("translation_x", "pixels"),
        ("translation_y", "pixels"),
        ("rotation_deg", "degrees"),
        ("edge_coverage", "unitless"),
        ("missing_ratio", "unitless"),
    ]
    .into_iter()
    .map(|(name, unit)| MeasurementDescriptor {
        field_id: StageOutputFieldId::new(name).unwrap(),
        value_type: ExpressionType::Float64,
        unit: unit.into(),
    })
    .collect();
    OutputContract {
        stage_output_type: StageOutputType(super::STAGE_OUTPUT_TYPE.into()),
        stage_output_fields,
        decision_fields,
        measurements,
        defects: vec![],
        visualization: vec![
            visualization(
                VisualizationSemantic::SearchRegion,
                VisualizationGeometryKind::PixelRect,
                1,
            ),
            visualization(
                VisualizationSemantic::ExpectedTemplate,
                VisualizationGeometryKind::PixelPointSet,
                8192,
            ),
            visualization(
                VisualizationSemantic::BestMatch,
                VisualizationGeometryKind::PixelPointSet,
                8192,
            ),
            visualization(
                VisualizationSemantic::MissingTemplate,
                VisualizationGeometryKind::PixelPointSet,
                8192,
            ),
        ],
    }
}

fn visualization(
    semantic: VisualizationSemantic,
    geometry_kind: VisualizationGeometryKind,
    max_elements: usize,
) -> VisualizationDescriptor {
    VisualizationDescriptor {
        semantic,
        geometry_kind,
        coordinate_system: VisualizationCoordinateSystem::FramePixelTopLeftV1,
        max_elements,
    }
}

pub(super) fn parameter_error_descriptors() -> Vec<ParameterErrorDescriptor> {
    let mut suffixes = vec![
        "invalid_parameters".to_owned(),
        "unknown_field".to_owned(),
        "invalid_template".to_owned(),
        "threshold_order".to_owned(),
        "invalid_search_roi".to_owned(),
        "dimension_mismatch".to_owned(),
    ];
    suffixes.extend(
        FIELD_IDS
            .into_iter()
            .map(|field| format!("invalid_{field}")),
    );
    suffixes
        .into_iter()
        .map(|suffix| ParameterErrorDescriptor {
            code: format!("operator.{OPERATOR_ID}.parameter.{suffix}"),
            path: ParameterPath::root(),
        })
        .collect()
}

fn validate_relations(
    value: &crate::scheme_config::ParameterValue,
) -> Result<(), ParameterValidationError> {
    match parse_strict(value) {
        Ok(_) => Ok(()),
        Err(StrictParameterError::Validation(error)) => Err(error),
        Err(StrictParameterError::Template(reason)) => Err(ParameterValidationError {
            path: crate::scheme_config::error::ParameterPath::root().with(
                ParameterPathSegment::Field(
                    ParameterFieldId::new("template").expect("static parameter field id"),
                ),
            ),
            code: format!("operator.{OPERATOR_ID}.parameter.invalid_template"),
            diagnostic: format!("TemplateCodecError::{reason:?}"),
        }),
    }
}

fn roi_schema() -> ParameterSchema {
    object(vec![
        field("x", unbounded_float()),
        field("y", unbounded_float()),
        field("width", unbounded_float()),
        field("height", unbounded_float()),
    ])
}

fn template_schema() -> ParameterSchema {
    object(vec![
        field("template_format_version", unbounded_int()),
        field("canonical_width", unbounded_int()),
        field("canonical_height", unbounded_int()),
        field(
            "coordinate_system",
            ParameterSchema::String {
                min_length: 0,
                max_length: usize::MAX,
            },
        ),
        field("element_count", unbounded_int()),
        field(
            "point_data_base64",
            ParameterSchema::String {
                min_length: 0,
                max_length: usize::MAX,
            },
        ),
        field(
            "integrity_crc32",
            ParameterSchema::String {
                min_length: 0,
                max_length: usize::MAX,
            },
        ),
    ])
}

fn object(fields: Vec<ParameterField>) -> ParameterSchema {
    ParameterSchema::Object { fields }
}

fn field(name: &str, schema: ParameterSchema) -> ParameterField {
    ParameterField {
        field_id: ParameterFieldId::new(name).expect("static parameter field id"),
        required: true,
        schema,
    }
}

fn int(minimum: i64, maximum: i64) -> ParameterSchema {
    ParameterSchema::Int64 {
        minimum: Some(minimum),
        maximum: Some(maximum),
    }
}

fn unbounded_int() -> ParameterSchema {
    ParameterSchema::Int64 {
        minimum: None,
        maximum: None,
    }
}

fn float(minimum: f64, maximum: f64) -> ParameterSchema {
    ParameterSchema::Float64 {
        minimum: Some(FloatBound {
            value: FiniteF64::new(minimum).expect("finite static minimum"),
            inclusive: true,
        }),
        maximum: Some(FloatBound {
            value: FiniteF64::new(maximum).expect("finite static maximum"),
            inclusive: true,
        }),
    }
}

fn unbounded_float() -> ParameterSchema {
    ParameterSchema::Float64 {
        minimum: None,
        maximum: None,
    }
}

fn map_schema_error(mut error: ParameterValidationError) -> ParameterValidationError {
    let suffix = match error.path.segments.first() {
        None if error.code.ends_with(".unknown_field") => "unknown_field".into(),
        None => "invalid_parameters".into(),
        Some(ParameterPathSegment::Field(field)) if field.as_str() == "template" => {
            "invalid_template".into()
        }
        Some(ParameterPathSegment::Field(field)) => format!("invalid_{}", field.as_str()),
        Some(_) => "invalid_parameters".into(),
    };
    error.code = format!("operator.{OPERATOR_ID}.parameter.{suffix}");
    error
}
