//! Parameter contracts for the future shape_template_match operator.

mod contracts;

use crate::scheme::model::ParameterValue;
use crate::scheme::operators::color_mean_match::NormalizedRoi;
pub use crate::shape::codec::MAX_POINT_DATA_BASE64_LEN;
pub use crate::shape::matching::{
    MAX_COVERAGE_RATIO, MAX_MATCH_DISTANCE_PX, MAX_ROTATION_DEG, MAX_TRANSLATION_PX,
};
pub use crate::shape::preprocess::{
    MAX_GRADIENT_THRESHOLD, RECOMMENDED_HIGH_THRESHOLD, RECOMMENDED_LOW_THRESHOLD,
};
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
    pub template: ParameterValue,
    pub low_threshold: i64,
    pub high_threshold: i64,
    pub maximum_translation_x_px: i64,
    pub maximum_translation_y_px: i64,
    pub maximum_rotation_deg: f64,
    pub maximum_match_distance: f64,
    pub minimum_edge_coverage: f64,
    pub maximum_missing_ratio: f64,
}

pub use contracts::parameter_contract;

#[cfg(test)]
mod tests {
    #[path = "schema.rs"]
    mod schema;
}
