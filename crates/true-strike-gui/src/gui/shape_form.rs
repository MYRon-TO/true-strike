//! Pure string form state for shape-template-match authoring.

#[cfg(test)]
use crate::application::editing::ShapeTemplateSummary;
use crate::application::editing::{
    MAX_COVERAGE_RATIO, MAX_GRADIENT_THRESHOLD, MAX_MATCH_DISTANCE_PX, MAX_ROTATION_DEG,
    MAX_TRANSLATION_PX, RECOMMENDED_HIGH_THRESHOLD, RECOMMENDED_LOW_THRESHOLD,
    RECOMMENDED_MAXIMUM_ROTATION_DEG, RECOMMENDED_MAXIMUM_TRANSLATION_X_PX,
    RECOMMENDED_MAXIMUM_TRANSLATION_Y_PX, ShapeEditorValues,
};
use crate::domain::geometry::NormalizedRoi;
#[cfg(test)]
use crate::shape::{matching::MatchParameters, preprocess::EdgeThresholds};
#[cfg(any(test, feature = "test-support"))]
use crate::{
    builtin_operators::shape_template_match::{
        ShapeTemplateMatchParameters,
        authoring::{AuthoringError, AuthoringValues, parse_authoring_parameters},
    },
    scheme::ParameterValue,
};

use crate::gui::tolerance::{
    DEFAULT_TOLERANCE_PERCENT, ShapeTolerance, ToleranceEditMode, TolerancePercentInput,
    TolerancePercentState, shape_tolerance_from_percent, shape_tolerance_percent,
};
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
    pub tolerance_edit_mode: ToleranceEditMode,
    pub tolerance_percent_state: TolerancePercentState,
    pub tolerance_percent_input: TolerancePercentInput,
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
            maximum_match_distance: shape_tolerance_from_percent(DEFAULT_TOLERANCE_PERCENT)
                .expect("the default percentage is in range")
                .maximum_match_distance
                .to_string(),
            minimum_edge_coverage: shape_tolerance_from_percent(DEFAULT_TOLERANCE_PERCENT)
                .expect("the default percentage is in range")
                .minimum_edge_coverage
                .to_string(),
            maximum_missing_ratio: shape_tolerance_from_percent(DEFAULT_TOLERANCE_PERCENT)
                .expect("the default percentage is in range")
                .maximum_missing_ratio
                .to_string(),
            tolerance_edit_mode: ToleranceEditMode::Simplified,
            tolerance_percent_state: TolerancePercentState::Mapped(DEFAULT_TOLERANCE_PERCENT),
            tolerance_percent_input: TolerancePercentInput::mapped(DEFAULT_TOLERANCE_PERCENT),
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

impl ShapeTemplateMatchForm {
    pub fn from_values(parsed: &ShapeEditorValues) -> Self {
        let mut form = Self {
            search_roi_x: parsed.search_roi.x.to_string(),
            search_roi_y: parsed.search_roi.y.to_string(),
            search_roi_width: parsed.search_roi.width.to_string(),
            search_roi_height: parsed.search_roi.height.to_string(),
            preprocessing: ShapePreprocessingForm {
                low_threshold: parsed.low_threshold.to_string(),
                high_threshold: parsed.high_threshold.to_string(),
            },
            maximum_translation_x_px: parsed.maximum_translation_x_px.to_string(),
            maximum_translation_y_px: parsed.maximum_translation_y_px.to_string(),
            maximum_rotation_deg: parsed.maximum_rotation_deg.to_string(),
            maximum_match_distance: parsed.maximum_match_distance.to_string(),
            minimum_edge_coverage: parsed.minimum_edge_coverage.to_string(),
            maximum_missing_ratio: parsed.maximum_missing_ratio.to_string(),
            ..Self::default()
        };
        form.refresh_tolerance_percent_state();
        form
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn from_parameters(parameters: &ParameterValue) -> Result<Self, AuthoringError> {
        let parsed = parse_authoring_parameters(parameters)?;
        Ok(Self::from_parsed(&parsed))
    }

    pub fn set_tolerance_edit_mode(&mut self, mode: ToleranceEditMode) {
        self.tolerance_edit_mode = mode;
    }

    pub fn set_tolerance_percent(&mut self, percent: u8) -> bool {
        let Some(mapped) = shape_tolerance_from_percent(percent) else {
            return false;
        };
        self.maximum_match_distance = mapped.maximum_match_distance.to_string();
        self.minimum_edge_coverage = mapped.minimum_edge_coverage.to_string();
        self.maximum_missing_ratio = mapped.maximum_missing_ratio.to_string();
        self.tolerance_percent_state = TolerancePercentState::Mapped(percent);
        self.tolerance_percent_input = TolerancePercentInput::mapped(percent);
        true
    }

    pub fn edit_tolerance_percent(&mut self, text: String) -> bool {
        let Some(percent) = self.tolerance_percent_input.parse(text) else {
            return false;
        };
        self.set_tolerance_percent(percent)
    }

    pub(crate) fn refresh_tolerance_percent_state(&mut self) {
        self.tolerance_percent_state = match (
            self.maximum_match_distance.parse::<f64>(),
            self.minimum_edge_coverage.parse::<f64>(),
            self.maximum_missing_ratio.parse::<f64>(),
        ) {
            (Ok(maximum_match_distance), Ok(minimum_edge_coverage), Ok(maximum_missing_ratio)) => {
                shape_tolerance_percent(ShapeTolerance {
                    maximum_match_distance,
                    minimum_edge_coverage,
                    maximum_missing_ratio,
                })
                .map_or(TolerancePercentState::Custom, TolerancePercentState::Mapped)
            }
            _ => TolerancePercentState::Custom,
        };
        self.tolerance_percent_input = match self.tolerance_percent_state {
            TolerancePercentState::Mapped(percent) => TolerancePercentInput::mapped(percent),
            TolerancePercentState::Custom => TolerancePercentInput::custom(),
        };
    }

    pub(crate) fn set_roi(&mut self, roi: crate::gui::preview_geometry::NormalizedRect) {
        self.search_roi_x = roi.x.to_string();
        self.search_roi_y = roi.y.to_string();
        self.search_roi_width = roi.width.to_string();
        self.search_roi_height = roi.height.to_string();
    }

    pub(in crate::gui) fn roi(&self) -> Result<NormalizedRoi, ShapeFormError> {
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
        Ok(NormalizedRoi {
            x,
            y,
            width,
            height,
        })
    }

    pub(in crate::gui) fn extraction_values(
        &self,
    ) -> Result<(NormalizedRoi, crate::gui::ShapePreprocessing), ShapeFormError> {
        let roi = self.roi()?;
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
        Ok((
            roi,
            crate::gui::ShapePreprocessing {
                low_threshold: low as u16,
                high_threshold: high as u16,
            },
        ))
    }

    pub fn edit_values(&self) -> Result<ShapeEditorValues, ShapeFormError> {
        let (search_roi, thresholds) = self.extraction_values()?;
        if let Some(message) = self.tolerance_percent_input.error {
            return Err(error(ShapeField::MaximumMatchDistance, message));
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
        Ok(ShapeEditorValues {
            search_roi,
            low_threshold: thresholds.low_threshold,
            high_threshold: thresholds.high_threshold,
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
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn authoring_values(&self) -> Result<AuthoringValues, ShapeFormError> {
        self.edit_values()
            .map(|values| crate::shape::AuthoringValues {
                search_roi: values.search_roi,
                thresholds: crate::shape::preprocess::EdgeThresholds {
                    low: values.low_threshold,
                    high: values.high_threshold,
                },
                match_parameters: crate::shape::matching::MatchParameters {
                    maximum_translation_x_px: values.maximum_translation_x_px,
                    maximum_translation_y_px: values.maximum_translation_y_px,
                    maximum_rotation_deg: values.maximum_rotation_deg,
                    maximum_match_distance: values.maximum_match_distance,
                    minimum_edge_coverage: values.minimum_edge_coverage,
                    maximum_missing_ratio: values.maximum_missing_ratio,
                },
            })
    }

    #[cfg(any(test, feature = "test-support"))]
    fn from_parsed(parsed: &ShapeTemplateMatchParameters) -> Self {
        let roi = parsed.search_roi;
        let matches = parsed.match_parameters;
        let tolerance_percent_state = shape_tolerance_percent(ShapeTolerance {
            maximum_match_distance: matches.maximum_match_distance,
            minimum_edge_coverage: matches.minimum_edge_coverage,
            maximum_missing_ratio: matches.maximum_missing_ratio,
        })
        .map_or(TolerancePercentState::Custom, TolerancePercentState::Mapped);
        let tolerance_percent_input = match tolerance_percent_state {
            TolerancePercentState::Mapped(percent) => TolerancePercentInput::mapped(percent),
            TolerancePercentState::Custom => TolerancePercentInput::custom(),
        };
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
            tolerance_edit_mode: ToleranceEditMode::Simplified,
            tolerance_percent_state,
            tolerance_percent_input,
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

    #[test]
    fn tolerance_shape_default_mapped_custom_and_mode_switch_preserve_all_parameters() {
        assert_eq!(
            ShapeTemplateMatchForm::default().tolerance_percent_state,
            TolerancePercentState::Mapped(50)
        );
        let template =
            ShapeTemplate::new(1280, 720, (0..32).map(|x| EdgePoint { x, y: 1 }).collect())
                .unwrap();
        let mut mapped = complete();
        mapped.preprocessing.low_threshold = "113".into();
        mapped.preprocessing.high_threshold = "225".into();
        mapped.maximum_translation_x_px = "14".into();
        mapped.maximum_translation_y_px = "13".into();
        mapped.maximum_rotation_deg = "4.5".into();
        assert!(mapped.set_tolerance_percent(73));
        let original = build_new_parameters(&template, mapped.authoring_values().unwrap()).unwrap();
        let mut loaded = ShapeTemplateMatchForm::from_parameters(&original).unwrap();
        assert_eq!(
            loaded.tolerance_percent_state,
            TolerancePercentState::Mapped(73)
        );
        loaded.set_tolerance_edit_mode(ToleranceEditMode::Detailed);
        loaded.set_tolerance_edit_mode(ToleranceEditMode::Simplified);
        assert_eq!(
            build_new_parameters(&template, loaded.authoring_values().unwrap()).unwrap(),
            original
        );

        loaded.maximum_missing_ratio = "0.333".into();
        let custom = build_new_parameters(&template, loaded.authoring_values().unwrap()).unwrap();
        let custom_loaded = ShapeTemplateMatchForm::from_parameters(&custom).unwrap();
        assert_eq!(
            custom_loaded.tolerance_percent_state,
            TolerancePercentState::Custom
        );
        assert_eq!(
            build_new_parameters(&template, custom_loaded.authoring_values().unwrap()).unwrap(),
            custom
        );
    }

    #[test]
    fn setting_shape_tolerance_changes_only_three_mapped_fields() {
        let mut form = complete();
        form.search_roi_x = "0.125".into();
        form.preprocessing.low_threshold = "113".into();
        form.preprocessing.high_threshold = "225".into();
        form.maximum_translation_x_px = "14".into();
        form.maximum_translation_y_px = "13".into();
        form.maximum_rotation_deg = "4.5".into();
        let before = form.clone();
        assert!(form.set_tolerance_percent(80));
        assert_eq!(
            (
                &form.search_roi_x,
                &form.search_roi_y,
                &form.search_roi_width,
                &form.search_roi_height
            ),
            (
                &before.search_roi_x,
                &before.search_roi_y,
                &before.search_roi_width,
                &before.search_roi_height
            )
        );
        assert_eq!(form.preprocessing, before.preprocessing);
        assert_eq!(
            form.maximum_translation_x_px,
            before.maximum_translation_x_px
        );
        assert_eq!(
            form.maximum_translation_y_px,
            before.maximum_translation_y_px
        );
        assert_eq!(form.maximum_rotation_deg, before.maximum_rotation_deg);
        assert_eq!(form.maximum_match_distance, "4.800000000000001");
        assert_eq!(form.minimum_edge_coverage, "0.6319999999999999");
        assert_eq!(form.maximum_missing_ratio, "0.36800000000000005");
        let after_valid = form.clone();
        assert!(!form.set_tolerance_percent(101));
        assert_eq!(form, after_valid);
    }

    #[test]
    fn shape_tolerance_integer_input_maps_and_invalid_input_preserves_authority() {
        let mut form = ShapeTemplateMatchForm::default();
        let authority = (
            form.maximum_match_distance.clone(),
            form.minimum_edge_coverage.clone(),
            form.maximum_missing_ratio.clone(),
            form.tolerance_percent_state,
        );
        for invalid in ["", "-1", "+1", "1.5", "abc", "101"] {
            assert!(!form.edit_tolerance_percent(invalid.into()));
            assert_eq!(
                (
                    &form.maximum_match_distance,
                    &form.minimum_edge_coverage,
                    &form.maximum_missing_ratio,
                    form.tolerance_percent_state
                ),
                (&authority.0, &authority.1, &authority.2, authority.3)
            );
            assert!(form.tolerance_percent_input.error.is_some());
        }
        for percent in [0, 50, 100] {
            assert!(form.edit_tolerance_percent(percent.to_string()));
            assert_eq!(
                form.tolerance_percent_state,
                TolerancePercentState::Mapped(percent)
            );
            assert_eq!(form.tolerance_percent_input.text, percent.to_string());
        }
    }
}
