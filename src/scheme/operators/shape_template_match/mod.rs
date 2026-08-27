//! Parameter contracts and immutable construction for the future shape_template_match operator.

mod contracts;

use std::sync::Arc;

use crate::config::{MAX_FRAME_HEIGHT, MAX_FRAME_WIDTH};
use crate::domain::id::ParameterFieldId;
use crate::scheme::error::{ParameterPath, ParameterPathSegment};
use crate::scheme::model::ParameterValue;
use crate::scheme::operators::color_mean_match::NormalizedRoi;
use crate::scheme::registry::ParameterValidationError;
pub use crate::shape::codec::MAX_POINT_DATA_BASE64_LEN;
use crate::shape::codec::TemplateCodecError;
use crate::shape::matching::MatchParameters;
pub use crate::shape::matching::{
    MAX_COVERAGE_RATIO, MAX_MATCH_DISTANCE_PX, MAX_ROTATION_DEG, MAX_TRANSLATION_PX,
};
use crate::shape::preprocess::EdgeThresholds;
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
pub struct ShapeTemplateMatchExecutable {
    parameters: ShapeTemplateMatchParameters,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StrictParameterError {
    Validation(ParameterValidationError),
    Template(TemplateCodecError),
}

pub use contracts::parameter_contract;

pub fn parse_validated_search_roi(value: &ParameterValue) -> NormalizedRoi {
    let root = object(value);
    parse_roi(member(root, "search_roi"))
}

#[allow(dead_code, reason = "wired into the descriptor builder in WU4")]
pub(crate) fn build(value: &ParameterValue) -> Arc<ShapeTemplateMatchExecutable> {
    let parameters = parse_strict(value).unwrap_or_else(|error| {
        panic!("validated shape parameters failed strict parse: {error:?}")
    });
    Arc::new(ShapeTemplateMatchExecutable { parameters })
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
        crate::shape::codec::decode(template_value).map_err(StrictParameterError::Template)?;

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
    #[path = "relations.rs"]
    mod relations;
    #[path = "schema.rs"]
    mod schema;
}
