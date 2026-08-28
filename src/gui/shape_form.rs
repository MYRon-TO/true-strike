//! Pure string form state for shape-template-match authoring.

use crate::scheme::ParameterValue;
use crate::scheme::operators::color_mean_match::NormalizedRoi;
use crate::scheme::operators::shape_template_match::{
    MAX_COVERAGE_RATIO, MAX_GRADIENT_THRESHOLD, MAX_MATCH_DISTANCE_PX, MAX_ROTATION_DEG,
    MAX_TRANSLATION_PX, RECOMMENDED_HIGH_THRESHOLD, RECOMMENDED_LOW_THRESHOLD,
    RECOMMENDED_MAXIMUM_MATCH_DISTANCE, RECOMMENDED_MAXIMUM_MISSING_RATIO,
    RECOMMENDED_MAXIMUM_ROTATION_DEG, RECOMMENDED_MAXIMUM_TRANSLATION_X_PX,
    RECOMMENDED_MAXIMUM_TRANSLATION_Y_PX, RECOMMENDED_MINIMUM_EDGE_COVERAGE,
    ShapeTemplateMatchParameters,
    authoring::{AuthoringError, AuthoringValues, parse_authoring_parameters},
};
use crate::shape::matching::MatchParameters;
use crate::shape::preprocess::EdgeThresholds;
use crate::shape::template::ShapeTemplate;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShapePreprocessingForm {
    pub low_threshold: String,
    pub high_threshold: String,
}

impl Default for ShapePreprocessingForm {
    fn default() -> Self {
        Self {
            low_threshold: RECOMMENDED_LOW_THRESHOLD.to_string(),
            high_threshold: RECOMMENDED_HIGH_THRESHOLD.to_string(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShapeTemplateMatchForm {
    pub search_roi_x: String,
    pub search_roi_y: String,
    pub search_roi_width: String,
    pub search_roi_height: String,
    pub preprocessing: ShapePreprocessingForm,
    pub maximum_translation_x_px: String,
    pub maximum_translation_y_px: String,
    pub maximum_rotation_deg: String,
    pub maximum_match_distance: String,
    pub minimum_edge_coverage: String,
    pub maximum_missing_ratio: String,
}

impl Default for ShapeTemplateMatchForm {
    fn default() -> Self {
        Self {
            search_roi_x: String::new(),
            search_roi_y: String::new(),
            search_roi_width: String::new(),
            search_roi_height: String::new(),
            preprocessing: ShapePreprocessingForm::default(),
            maximum_translation_x_px: RECOMMENDED_MAXIMUM_TRANSLATION_X_PX.to_string(),
            maximum_translation_y_px: RECOMMENDED_MAXIMUM_TRANSLATION_Y_PX.to_string(),
            maximum_rotation_deg: RECOMMENDED_MAXIMUM_ROTATION_DEG.to_string(),
            maximum_match_distance: RECOMMENDED_MAXIMUM_MATCH_DISTANCE.to_string(),
            minimum_edge_coverage: RECOMMENDED_MINIMUM_EDGE_COVERAGE.to_string(),
            maximum_missing_ratio: RECOMMENDED_MAXIMUM_MISSING_RATIO.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShapeField {
    SearchRoiX,
    SearchRoiY,
    SearchRoiWidth,
    SearchRoiHeight,
    LowThreshold,
    HighThreshold,
    MaximumTranslationX,
    MaximumTranslationY,
    MaximumRotation,
    MaximumMatchDistance,
    MinimumCoverage,
    MaximumMissingRatio,
    SearchRoi,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShapeFormError {
    pub field: ShapeField,
    pub message: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShapeTemplateSummary {
    pub canonical_width: u16,
    pub canonical_height: u16,
    pub edge_count: u32,
}

impl ShapeTemplateSummary {
    pub fn from_template(template: &ShapeTemplate) -> Self {
        Self {
            canonical_width: template.canonical_width(),
            canonical_height: template.canonical_height(),
            edge_count: template.element_count(),
        }
    }
}

impl ShapeTemplateMatchForm {
    pub fn from_parameters(parameters: &ParameterValue) -> Result<Self, AuthoringError> {
        let parsed = parse_authoring_parameters(parameters)?;
        Ok(Self::from_parsed(&parsed))
    }

    pub(crate) fn set_roi(&mut self, roi: crate::gui::preview_geometry::NormalizedRect) {
        self.search_roi_x = roi.x.to_string();
        self.search_roi_y = roi.y.to_string();
        self.search_roi_width = roi.width.to_string();
        self.search_roi_height = roi.height.to_string();
    }

    pub fn authoring_values(&self) -> Result<AuthoringValues, ShapeFormError> {
        let x = parse_float(&self.search_roi_x, ShapeField::SearchRoiX)?;
        let y = parse_float(&self.search_roi_y, ShapeField::SearchRoiY)?;
        let width = parse_float(&self.search_roi_width, ShapeField::SearchRoiWidth)?;
        let height = parse_float(&self.search_roi_height, ShapeField::SearchRoiHeight)?;
        if !(0.0..1.0).contains(&x)
            || !(0.0..1.0).contains(&y)
            || width <= 0.0
            || height <= 0.0
            || x + width > 1.0
            || y + height > 1.0
        {
            return Err(error(ShapeField::SearchRoi, "搜索区域必须位于归一化画面内"));
        }
        let low = parse_integer(&self.preprocessing.low_threshold, ShapeField::LowThreshold)?;
        let high = parse_integer(
            &self.preprocessing.high_threshold,
            ShapeField::HighThreshold,
        )?;
        if low == 0 || low > u64::from(MAX_GRADIENT_THRESHOLD) {
            return Err(error(ShapeField::LowThreshold, "低阈值超出范围"));
        }
        if high > u64::from(MAX_GRADIENT_THRESHOLD) {
            return Err(error(ShapeField::HighThreshold, "高阈值超出范围"));
        }
        if low > high {
            return Err(error(ShapeField::HighThreshold, "低阈值不得高于高阈值"));
        }
        let tx = bounded_integer(
            &self.maximum_translation_x_px,
            ShapeField::MaximumTranslationX,
            u64::from(MAX_TRANSLATION_PX),
        )?;
        let ty = bounded_integer(
            &self.maximum_translation_y_px,
            ShapeField::MaximumTranslationY,
            u64::from(MAX_TRANSLATION_PX),
        )?;
        Ok(AuthoringValues {
            search_roi: NormalizedRoi {
                x,
                y,
                width,
                height,
            },
            thresholds: EdgeThresholds {
                low: low as u16,
                high: high as u16,
            },
            match_parameters: MatchParameters {
                maximum_translation_x_px: tx as u8,
                maximum_translation_y_px: ty as u8,
                maximum_rotation_deg: bounded_float(
                    &self.maximum_rotation_deg,
                    ShapeField::MaximumRotation,
                    MAX_ROTATION_DEG,
                )?,
                maximum_match_distance: bounded_float(
                    &self.maximum_match_distance,
                    ShapeField::MaximumMatchDistance,
                    MAX_MATCH_DISTANCE_PX,
                )?,
                minimum_edge_coverage: bounded_float(
                    &self.minimum_edge_coverage,
                    ShapeField::MinimumCoverage,
                    MAX_COVERAGE_RATIO,
                )?,
                maximum_missing_ratio: bounded_float(
                    &self.maximum_missing_ratio,
                    ShapeField::MaximumMissingRatio,
                    MAX_COVERAGE_RATIO,
                )?,
            },
        })
    }

    fn from_parsed(parsed: &ShapeTemplateMatchParameters) -> Self {
        let roi = parsed.search_roi;
        let matches = parsed.match_parameters;
        Self {
            search_roi_x: roi.x.to_string(),
            search_roi_y: roi.y.to_string(),
            search_roi_width: roi.width.to_string(),
            search_roi_height: roi.height.to_string(),
            preprocessing: ShapePreprocessingForm {
                low_threshold: parsed.thresholds.low.to_string(),
                high_threshold: parsed.thresholds.high.to_string(),
            },
            maximum_translation_x_px: matches.maximum_translation_x_px.to_string(),
            maximum_translation_y_px: matches.maximum_translation_y_px.to_string(),
            maximum_rotation_deg: matches.maximum_rotation_deg.to_string(),
            maximum_match_distance: matches.maximum_match_distance.to_string(),
            minimum_edge_coverage: matches.minimum_edge_coverage.to_string(),
            maximum_missing_ratio: matches.maximum_missing_ratio.to_string(),
        }
    }
}

fn parse_float(text: &str, field: ShapeField) -> Result<f64, ShapeFormError> {
    if text.is_empty() || text.trim() != text {
        return Err(error(field, "请输入无空白的数值"));
    }
    text.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or(error(field, "数值必须有限"))
}
fn parse_integer(text: &str, field: ShapeField) -> Result<u64, ShapeFormError> {
    if text.is_empty() || text.trim() != text {
        return Err(error(field, "请输入无空白的整数"));
    }
    text.parse::<u64>()
        .map_err(|_| error(field, "请输入非负整数"))
}
fn bounded_integer(text: &str, field: ShapeField, maximum: u64) -> Result<u64, ShapeFormError> {
    let value = parse_integer(text, field)?;
    if value > maximum {
        Err(error(field, "整数超出范围"))
    } else {
        Ok(value)
    }
}
fn bounded_float(text: &str, field: ShapeField, maximum: f64) -> Result<f64, ShapeFormError> {
    let value = parse_float(text, field)?;
    if !(0.0..=maximum).contains(&value) {
        Err(error(field, "数值超出范围"))
    } else {
        Ok(value)
    }
}
fn error(field: ShapeField, message: &'static str) -> ShapeFormError {
    ShapeFormError { field, message }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheme::operators::shape_template_match::authoring::build_new_parameters;
    use crate::shape::template::{EdgePoint, ShapeTemplate};

    fn complete() -> ShapeTemplateMatchForm {
        ShapeTemplateMatchForm {
            search_roi_x: "0".into(),
            search_roi_y: "0".into(),
            search_roi_width: "1".into(),
            search_roi_height: "1".into(),
            ..ShapeTemplateMatchForm::default()
        }
    }

    #[test]
    fn defaults_are_production_recommendations() {
        let form = complete();
        let values = form.authoring_values().unwrap();
        assert_eq!(
            values.thresholds,
            EdgeThresholds {
                low: RECOMMENDED_LOW_THRESHOLD,
                high: RECOMMENDED_HIGH_THRESHOLD
            }
        );
        assert_eq!(values.match_parameters, MatchParameters::default());
    }

    #[test]
    fn malformed_nonfinite_integer_range_relation_and_roi_are_field_specific() {
        let mut form = complete();
        form.maximum_rotation_deg = " NaN".into();
        assert_eq!(
            form.authoring_values().unwrap_err().field,
            ShapeField::MaximumRotation
        );
        form.maximum_rotation_deg = "inf".into();
        assert_eq!(
            form.authoring_values().unwrap_err().field,
            ShapeField::MaximumRotation
        );
        form.maximum_rotation_deg = "5".into();
        form.maximum_translation_x_px = "1.0".into();
        assert_eq!(
            form.authoring_values().unwrap_err().field,
            ShapeField::MaximumTranslationX
        );
        form.maximum_translation_x_px = (u64::from(MAX_TRANSLATION_PX) + 1).to_string();
        assert_eq!(
            form.authoring_values().unwrap_err().field,
            ShapeField::MaximumTranslationX
        );
        form.maximum_translation_x_px = "1".into();
        form.preprocessing.low_threshold = "300".into();
        form.preprocessing.high_threshold = "200".into();
        assert_eq!(
            form.authoring_values().unwrap_err().field,
            ShapeField::HighThreshold
        );
        form.preprocessing = ShapePreprocessingForm::default();
        form.search_roi_width = "2".into();
        assert_eq!(
            form.authoring_values().unwrap_err().field,
            ShapeField::SearchRoi
        );
    }

    #[test]
    fn strict_parameters_round_trip_exact_values_and_summary_has_no_encoding_text() {
        let template =
            ShapeTemplate::new(1280, 720, (0..32).map(|x| EdgePoint { x, y: 0 }).collect())
                .unwrap();
        let original_values = complete().authoring_values().unwrap();
        let parameters = build_new_parameters(&template, original_values).unwrap();
        let rebuilt = ShapeTemplateMatchForm::from_parameters(&parameters).unwrap();
        assert_eq!(rebuilt.authoring_values().unwrap(), original_values);
        let summary = ShapeTemplateSummary::from_template(&template);
        assert_eq!(
            (
                summary.canonical_width,
                summary.canonical_height,
                summary.edge_count
            ),
            (1280, 720, 32)
        );
    }
}
