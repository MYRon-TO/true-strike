//! Parameter contracts and immutable construction for the future shape_template_match operator.

pub mod authoring;
mod contracts;

use std::borrow::Cow;
use std::{sync::Arc, time::Duration};

use crate::builtin_operators::registry::{
    BuildContract, CancellationContract, CancellationObservationMode, ExecutionContract,
    ExecutionErrorDescriptor, FrameAccess, InputContract, OperatorConfigDescriptor,
    OperatorDescriptor, ParameterValidationError,
};
use crate::domain::geometry::NormalizedRoi;
use crate::domain::{
    id::{OperatorId, ParameterFieldId, StageOutputFieldId},
    limits::{MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH},
};
use crate::execution_contracts::{
    ExecutableOperator, OperatorExecutionContext, OperatorExecutionError, OperatorOutcome,
};
use crate::execution_contracts::{
    Measurement, MeasurementUnit, MeasurementValue, PixelPoint, PixelPointSet, PixelRect,
    StageOutput, StageOutputField, StageOutputValue, Visualization, VisualizationGeometry,
    VisualizationPrimitive, VisualizationSemantic,
};
use crate::scheme_config::error::{ParameterPath, ParameterPathSegment};
use crate::scheme_config::model::ParameterValue;
pub use crate::shape::codec::MAX_POINT_DATA_BASE64_LEN;
use crate::shape::codec::{EncodedShapeTemplate, TemplateCodecError};
pub use crate::shape::matching::{
    MAX_COVERAGE_RATIO, MAX_MATCH_DISTANCE_PX, MAX_ROTATION_DEG, MAX_TRANSLATION_PX,
};
use crate::shape::matching::{
    MatchParameters, MatchingError, MatchingOutcome, match_shape_template,
};
use crate::shape::preprocess::{EdgeThresholds, ExtractionError, rasterized_roi_bounds};
pub use crate::shape::preprocess::{
    MAX_GRADIENT_THRESHOLD, RECOMMENDED_HIGH_THRESHOLD, RECOMMENDED_LOW_THRESHOLD,
};
use crate::shape::template::ShapeTemplate;
pub use crate::shape::template::{MAX_CANONICAL_HEIGHT, MAX_CANONICAL_WIDTH, MAX_EDGE_POINTS};

pub const OPERATOR_ID: &str = "shape_template_match";
pub const STAGE_OUTPUT_TYPE: &str = "shape_template_match_output_v1";

pub const RECOMMENDED_MAXIMUM_TRANSLATION_X_PX: i64 = 15;
pub const RECOMMENDED_MAXIMUM_TRANSLATION_Y_PX: i64 = 15;
pub const RECOMMENDED_MAXIMUM_ROTATION_DEG: f64 = 5.0;
pub const RECOMMENDED_MAXIMUM_MATCH_DISTANCE: f64 = 3.0;
pub const RECOMMENDED_MINIMUM_EDGE_COVERAGE: f64 = 0.77;
pub const RECOMMENDED_MAXIMUM_MISSING_RATIO: f64 = 0.23;

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeTemplateMatchParameters {
    pub search_roi: NormalizedRoi,
    pub template: ShapeTemplate,
    pub thresholds: EdgeThresholds,
    pub match_parameters: MatchParameters,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShapeTemplateMatchExecutable {
    parameters: ShapeTemplateMatchParameters,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StrictParameterError {
    Validation(ParameterValidationError),
    Template(TemplateCodecError),
}

pub use contracts::parameter_contract;

const TEMPLATE_FIELD_NAMES: [&str; 7] = [
    "template_format_version",
    "canonical_width",
    "canonical_height",
    "coordinate_system",
    "element_count",
    "point_data_base64",
    "integrity_crc32",
];

pub fn encode_template_parameter(
    template: &ShapeTemplate,
) -> Result<ParameterValue, TemplateCodecError> {
    let value = crate::shape::codec::encode(template)?;
    Ok(ParameterValue::Object(vec![
        (
            TEMPLATE_FIELD_NAMES[0].into(),
            ParameterValue::Int64(value.template_format_version),
        ),
        (
            TEMPLATE_FIELD_NAMES[1].into(),
            ParameterValue::Int64(value.canonical_width),
        ),
        (
            TEMPLATE_FIELD_NAMES[2].into(),
            ParameterValue::Int64(value.canonical_height),
        ),
        (
            TEMPLATE_FIELD_NAMES[3].into(),
            ParameterValue::String(value.coordinate_system.into_owned()),
        ),
        (
            TEMPLATE_FIELD_NAMES[4].into(),
            ParameterValue::Int64(value.element_count),
        ),
        (
            TEMPLATE_FIELD_NAMES[5].into(),
            ParameterValue::String(value.point_data_base64.into_owned()),
        ),
        (
            TEMPLATE_FIELD_NAMES[6].into(),
            ParameterValue::String(value.integrity_crc32.into_owned()),
        ),
    ]))
}

fn borrow_template_parameter(
    value: &ParameterValue,
) -> Result<EncodedShapeTemplate<'_>, TemplateCodecError> {
    let ParameterValue::Object(fields) = value else {
        return Err(TemplateCodecError::NotObject);
    };
    if fields.len() != TEMPLATE_FIELD_NAMES.len()
        || fields
            .iter()
            .zip(TEMPLATE_FIELD_NAMES)
            .any(|((name, _), expected)| name != expected)
    {
        return Err(TemplateCodecError::WrongFieldLayout);
    }
    let int = |index: usize| match &fields[index].1 {
        ParameterValue::Int64(value) => Ok(*value),
        _ => Err(TemplateCodecError::WrongFieldType),
    };
    let string = |index: usize| match &fields[index].1 {
        ParameterValue::String(value) => Ok(Cow::Borrowed(value.as_str())),
        _ => Err(TemplateCodecError::WrongFieldType),
    };
    // Preserve the historical type-check order: all integers, then all strings.
    Ok(EncodedShapeTemplate {
        template_format_version: int(0)?,
        canonical_width: int(1)?,
        canonical_height: int(2)?,
        element_count: int(4)?,
        coordinate_system: string(3)?,
        point_data_base64: string(5)?,
        integrity_crc32: string(6)?,
    })
}

pub fn decode_template_parameter(
    value: &ParameterValue,
) -> Result<ShapeTemplate, TemplateCodecError> {
    crate::shape::codec::decode(&borrow_template_parameter(value)?)
}

pub fn parse_validated_search_roi(value: &ParameterValue) -> NormalizedRoi {
    let root = object(value);
    parse_roi(member(root, "search_roi"))
}

#[allow(dead_code, reason = "also used through the descriptor builder")]
pub(crate) fn build(value: &ParameterValue) -> Arc<ShapeTemplateMatchExecutable> {
    let parameters = parse_strict(value).unwrap_or_else(|error| {
        panic!("validated shape parameters failed strict parse: {error:?}")
    });
    Arc::new(ShapeTemplateMatchExecutable { parameters })
}

fn build_operator(value: &ParameterValue) -> Arc<dyn ExecutableOperator> {
    build(value)
}

impl ExecutableOperator for ShapeTemplateMatchExecutable {
    fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome {
        let frame = context
            .frame
            .expect("shape_template_match requires a canonical Frame");
        match match_shape_template(
            frame,
            self.parameters.search_roi,
            &self.parameters.template,
            self.parameters.thresholds,
            self.parameters.match_parameters,
            Some(context.cancellation),
        ) {
            MatchingOutcome::Completed(result) => {
                completed_outcome(context.stage_id, frame, result, &self.parameters)
            }
            MatchingOutcome::Cancelled => OperatorOutcome::Cancelled,
            MatchingOutcome::Failed(error) => map_matching_error(error),
        }
    }
}

fn map_matching_error(error: MatchingError) -> OperatorOutcome {
    match error {
        MatchingError::InvalidParameters => {
            panic!("constructed shape_template_match has invalid parameters")
        }
        MatchingError::DimensionMismatch => failed(
            "preprocessing_failed",
            "frame ROI dimensions differ from template",
        ),
        MatchingError::Preprocess(error) => match error {
            ExtractionError::ArithmeticOverflow
            | ExtractionError::DimensionsExceeded
            | ExtractionError::CoordinateOutOfBounds
            | ExtractionError::TooManyEdges => {
                failed("internal_capacity_exceeded", &format!("{error:?}"))
            }
            _ => failed("preprocessing_failed", &format!("{error:?}")),
        },
    }
}

fn failed(suffix: &str, diagnostic: &str) -> OperatorOutcome {
    OperatorOutcome::Failed(OperatorExecutionError {
        code: format!("operator.{OPERATOR_ID}.execution.{suffix}"),
        diagnostic: diagnostic.into(),
    })
}

fn finite(
    value: f64,
    range: std::ops::RangeInclusive<f64>,
) -> crate::execution_contracts::FiniteF64 {
    assert!(value.is_finite() && range.contains(&value));
    crate::execution_contracts::FiniteF64::new(value).expect("checked finite shape output")
}

fn completed_outcome(
    stage_id: &crate::domain::id::StageId,
    frame: &crate::domain::frame::Frame,
    result: crate::shape::matching::MatchResult,
    parameters: &ShapeTemplateMatchParameters,
) -> OperatorOutcome {
    let (left, top, right, bottom) = rasterized_roi_bounds(frame, parameters.search_roi)
        .expect("validated search ROI must rasterize at execution");
    let finite_pixel = |value: u32| {
        crate::execution_contracts::FiniteF64::new(f64::from(value))
            .expect("pixel coordinate is finite")
    };
    let point = |x: i32, y: i32| {
        let x = i64::from(left) + i64::from(x);
        let y = i64::from(top) + i64::from(y);
        let x = crate::execution_contracts::FiniteF64::new(x as f64)
            .expect("pixel coordinate is finite");
        let y = crate::execution_contracts::FiniteF64::new(y as f64)
            .expect("pixel coordinate is finite");
        PixelPoint::new(x, y, frame)
    };
    let expected = parameters
        .template
        .edge_points()
        .iter()
        .map(|value| {
            point(i32::from(value.x), i32::from(value.y))
                .expect("expected template point outside Frame")
        })
        .collect();
    let transformed = result
        .transformed_template_points
        .iter()
        .filter_map(|value| point(value.x, value.y))
        .collect();
    let missing = result
        .missing_template_points
        .iter()
        .filter_map(|value| point(value.x, value.y))
        .collect();
    let primitives = vec![
        VisualizationPrimitive {
            source_stage_id: stage_id.clone(),
            semantic: VisualizationSemantic::SearchRegion,
            geometry: VisualizationGeometry::PixelRect(
                PixelRect::new(
                    finite_pixel(left),
                    finite_pixel(top),
                    finite_pixel(right - left),
                    finite_pixel(bottom - top),
                    frame,
                )
                .expect("search region outside Frame"),
            ),
        },
        VisualizationPrimitive {
            source_stage_id: stage_id.clone(),
            semantic: VisualizationSemantic::ExpectedTemplate,
            geometry: VisualizationGeometry::PixelPointSet(
                PixelPointSet::new(expected).expect("expected template exceeds point capacity"),
            ),
        },
        VisualizationPrimitive {
            source_stage_id: stage_id.clone(),
            semantic: VisualizationSemantic::BestMatch,
            geometry: VisualizationGeometry::PixelPointSet(
                PixelPointSet::new(transformed).expect("best match exceeds point capacity"),
            ),
        },
        VisualizationPrimitive {
            source_stage_id: stage_id.clone(),
            semantic: VisualizationSemantic::MissingTemplate,
            geometry: VisualizationGeometry::PixelPointSet(
                PixelPointSet::new(missing).expect("missing template exceeds point capacity"),
            ),
        },
    ];
    let p = result;
    let match_parameters = parameters.match_parameters;
    let values = [
        (
            "score",
            finite(p.score, 0.0..=8.0),
            MeasurementUnit::Unitless,
        ),
        (
            "translation_x",
            finite(
                p.translation_x,
                -f64::from(match_parameters.maximum_translation_x_px)
                    ..=f64::from(match_parameters.maximum_translation_x_px),
            ),
            MeasurementUnit::Pixels,
        ),
        (
            "translation_y",
            finite(
                p.translation_y,
                -f64::from(match_parameters.maximum_translation_y_px)
                    ..=f64::from(match_parameters.maximum_translation_y_px),
            ),
            MeasurementUnit::Pixels,
        ),
        (
            "rotation_deg",
            finite(
                p.rotation_deg,
                -match_parameters.maximum_rotation_deg..=match_parameters.maximum_rotation_deg,
            ),
            MeasurementUnit::Degrees,
        ),
        (
            "edge_coverage",
            finite(p.edge_coverage, 0.0..=1.0),
            MeasurementUnit::Unitless,
        ),
        (
            "missing_ratio",
            finite(p.missing_ratio, 0.0..=1.0),
            MeasurementUnit::Unitless,
        ),
    ];
    let mut fields = Vec::with_capacity(7);
    fields.push(StageOutputField {
        field_id: StageOutputFieldId::new("matched").unwrap(),
        value: StageOutputValue::Bool(p.matched),
    });
    fields.extend(values.iter().map(|(name, value, _)| StageOutputField {
        field_id: StageOutputFieldId::new(*name).unwrap(),
        value: StageOutputValue::Float64(*value),
    }));
    let measurements = values
        .iter()
        .map(|(name, value, unit)| Measurement {
            stage_id: stage_id.clone(),
            field_id: StageOutputFieldId::new(*name).unwrap(),
            value: MeasurementValue::Float64(*value),
            unit: *unit,
        })
        .collect();
    OperatorOutcome::Completed {
        output: StageOutput {
            output_type: crate::builtin_operators::registry::StageOutputType(
                STAGE_OUTPUT_TYPE.into(),
            ),
            fields,
        },
        measurements,
        defects: vec![],
        visualization: Visualization::Primitives(primitives),
    }
}

pub const MAX_CANCEL_LATENCY: Duration = Duration::from_millis(250);

pub fn descriptor() -> OperatorDescriptor {
    let parameter_contract = parameter_contract();
    let output_contract = contracts::output_contract();
    OperatorDescriptor {
        config: OperatorConfigDescriptor {
            operator_id: OperatorId::new(OPERATOR_ID).unwrap(),
            editor_display_name: "轮廓模板匹配".into(),
            editor_capability: Some(
                crate::scheme_config::OperatorEditorCapability::ShapeTemplateMatch,
            ),
            authoring_capability: Some(
                crate::scheme_config::OperatorAuthoringCapability::ShapeTemplate,
            ),
                parameter_contract,
            stage_output_type: output_contract.stage_output_type.clone(),
            stage_output_fields: output_contract.stage_output_fields.clone(),
            decision_fields: output_contract.decision_fields.clone(),
        },
        input_contract: InputContract {
            frame_access: FrameAccess::Required,
            prior_outputs: vec![],
            derived_artifacts: vec![],
        },
        output_contract,
        build_contract: BuildContract {
            typed_parameter_type: "ShapeTemplateMatchParameters",
            executable_operator_type: "ShapeTemplateMatchExecutable",
            builder: build_operator,
            postconditions: "immutable typed parameters and decoded template; no runtime input retained",
        },
        execution_contract: ExecutionContract {
            error_codes: ["preprocessing_failed", "internal_capacity_exceeded"]
                .into_iter()
                .map(|suffix| ExecutionErrorDescriptor {
                    code: format!("operator.{OPERATOR_ID}.execution.{suffix}"),
                })
                .collect(),
            determinism_contract: "fixed integer preprocessing, ordered bounded candidate search, and stable tie breaking for identical frame and parameters".into(),
            resource_contract: "temporary invocation storage is bounded by 18,624,512 bytes at deployment maxima and retained state is immutable".into(),
        },
        cancellation_contract: CancellationContract {
            observation_mode: CancellationObservationMode::Cooperative,
            checkpoints: vec![
                "ROI preprocessing at each bounded row or queue interval".into(),
                "distance transform at each bounded row interval".into(),
                "search after each bounded candidate interval".into(),
                "each reverse candidate".into(),
                "before output construction".into(),
            ],
            max_work_between_checkpoints: "at most 32 image rows, 1024 hysteresis queue elements, 8 search candidates, or one reverse candidate".into(),
            max_cancel_latency: MAX_CANCEL_LATENCY,
            cleanup_contract: "discard all uncommitted image, distance, candidate, and output buffers; publish no partial output".into(),
        },
        parameter_error_codes: contracts::parameter_error_descriptors(),
        artifact_error_codes: vec![],
    }
}

pub(crate) fn parse_strict(
    value: &ParameterValue,
) -> Result<ShapeTemplateMatchParameters, StrictParameterError> {
    let root = object(value);
    let low = integer(root, "low_threshold");
    let high = integer(root, "high_threshold");
    if low == 0 {
        return Err(relation_error(
            &["low_threshold"],
            "invalid_low_threshold",
            "low_threshold must be greater than zero",
        ));
    }
    if low > high {
        return Err(relation_error(
            &["high_threshold"],
            "threshold_order",
            "low_threshold must not exceed high_threshold",
        ));
    }

    let search_roi = parse_roi(member(root, "search_roi"));
    let (raster_width, raster_height) = validate_and_rasterize_roi(search_roi)?;
    let template_value = member(root, "template");
    let template_object = object(template_value);
    if integer(template_object, "canonical_width") != raster_width as i64
        || integer(template_object, "canonical_height") != raster_height as i64
    {
        return Err(relation_error(
            &["search_roi"],
            "dimension_mismatch",
            "search ROI raster dimensions differ from template dimensions",
        ));
    }
    let template =
        decode_template_parameter(template_value).map_err(StrictParameterError::Template)?;

    Ok(ShapeTemplateMatchParameters {
        search_roi,
        template,
        thresholds: EdgeThresholds {
            low: u16::try_from(low).expect("schema-bounded low threshold"),
            high: u16::try_from(high).expect("schema-bounded high threshold"),
        },
        match_parameters: MatchParameters {
            maximum_translation_x_px: u8::try_from(integer(root, "maximum_translation_x_px"))
                .expect("schema-bounded X translation"),
            maximum_translation_y_px: u8::try_from(integer(root, "maximum_translation_y_px"))
                .expect("schema-bounded Y translation"),
            maximum_rotation_deg: number(root, "maximum_rotation_deg"),
            maximum_match_distance: number(root, "maximum_match_distance"),
            minimum_edge_coverage: number(root, "minimum_edge_coverage"),
            maximum_missing_ratio: number(root, "maximum_missing_ratio"),
        },
    })
}

fn validate_and_rasterize_roi(roi: NormalizedRoi) -> Result<(u64, u64), StrictParameterError> {
    if !(0.0..1.0).contains(&roi.x) || !(0.0..1.0).contains(&roi.y) {
        return Err(relation_error(
            &["search_roi"],
            "invalid_search_roi",
            "search ROI origin is outside [0, 1)",
        ));
    }
    if !(0.0..=1.0).contains(&roi.width)
        || !(0.0..=1.0).contains(&roi.height)
        || roi.width == 0.0
        || roi.height == 0.0
    {
        return Err(relation_error(
            &["search_roi"],
            "invalid_search_roi",
            "search ROI size is outside (0, 1]",
        ));
    }
    let right = roi.x + roi.width;
    let bottom = roi.y + roi.height;
    if right > 1.0 || bottom > 1.0 {
        return Err(relation_error(
            &["search_roi"],
            "invalid_search_roi",
            "search ROI extends outside the frame",
        ));
    }
    if right <= roi.x || bottom <= roi.y {
        return Err(relation_error(
            &["search_roi"],
            "invalid_search_roi",
            "search ROI size is not representable",
        ));
    }

    let left_px = (roi.x * MAX_FRAME_WIDTH as f64).floor() as u64;
    let top_px = (roi.y * MAX_FRAME_HEIGHT as f64).floor() as u64;
    let right_px = (right * MAX_FRAME_WIDTH as f64).ceil() as u64;
    let bottom_px = (bottom * MAX_FRAME_HEIGHT as f64).ceil() as u64;
    let width = right_px.saturating_sub(left_px);
    let height = bottom_px.saturating_sub(top_px);
    if width == 0
        || height == 0
        || width > u64::from(MAX_CANONICAL_WIDTH)
        || height > u64::from(MAX_CANONICAL_HEIGHT)
    {
        return Err(relation_error(
            &["search_roi"],
            "invalid_search_roi",
            "search ROI raster dimensions are empty or exceed deployment limits",
        ));
    }
    Ok((width, height))
}

fn relation_error(path: &[&str], suffix: &str, diagnostic: &str) -> StrictParameterError {
    StrictParameterError::Validation(ParameterValidationError {
        path: path.iter().fold(ParameterPath::root(), |path, name| {
            path.with(ParameterPathSegment::Field(
                ParameterFieldId::new(*name).expect("static parameter field id"),
            ))
        }),
        code: format!("operator.{OPERATOR_ID}.parameter.{suffix}"),
        diagnostic: diagnostic.into(),
    })
}

fn object(value: &ParameterValue) -> &[(String, ParameterValue)] {
    let ParameterValue::Object(value) = value else {
        panic!("schema-validated Object")
    };
    value
}

fn member<'a>(object: &'a [(String, ParameterValue)], name: &str) -> &'a ParameterValue {
    &object
        .iter()
        .find(|(field, _)| field == name)
        .unwrap_or_else(|| panic!("schema-validated field {name}"))
        .1
}

fn integer(object: &[(String, ParameterValue)], name: &str) -> i64 {
    let ParameterValue::Int64(value) = member(object, name) else {
        panic!("schema-validated Int64 field {name}")
    };
    *value
}

fn number(object: &[(String, ParameterValue)], name: &str) -> f64 {
    let ParameterValue::Float64(value) = member(object, name) else {
        panic!("schema-validated Float64 field {name}")
    };
    value.get()
}

fn parse_roi(value: &ParameterValue) -> NormalizedRoi {
    let roi = object(value);
    NormalizedRoi {
        x: number(roi, "x"),
        y: number(roi, "y"),
        width: number(roi, "width"),
        height: number(roi, "height"),
    }
}

#[cfg(test)]
mod tests {
    #[path = "descriptor.rs"]
    mod descriptor;
    #[path = "execution.rs"]
    mod execution;
    #[path = "relations.rs"]
    mod relations;
    #[path = "schema.rs"]
    mod schema;
}
