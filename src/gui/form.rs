//! Local color editor form state consuming application values.

#[path = "shape_form.rs"]
mod shape_form;
pub use shape_form::{
    ShapeField, ShapeFormError, ShapePreprocessingForm, ShapeTemplateMatchForm,
    ShapeTemplateSummary,
};

use crate::gui::tolerance::{
    ColorTolerance, DEFAULT_TOLERANCE_PERCENT, ToleranceEditMode, TolerancePercentInput,
    TolerancePercentState, color_tolerance_from_percent, color_tolerance_percent,
};
#[cfg(test)]
use crate::{
    app_controller::snapshot::DraftConfigSnapshot,
    domain::id::OperatorId,
    scheme::{DraftMutation, ParameterValue, StageConfig},
};

#[cfg(test)]
pub const COLOR_MEAN_MATCH_OPERATOR_ID: &str =
    crate::builtin_operators::color_mean_match::OPERATOR_ID;
use crate::application::editing::{ColorEditorValues, EditRequest};
use crate::{domain::id::StageId, execution_contracts::FiniteF64};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ColorMeanMatchForm {
    pub roi_x: String,
    pub roi_y: String,
    pub roi_width: String,
    pub roi_height: String,
    pub target_h_deg: String,
    pub target_s: String,
    pub target_v: String,
    pub tolerance_h_deg: String,
    pub tolerance_s: String,
    pub tolerance_v: String,
    pub tolerance_edit_mode: ToleranceEditMode,
    pub tolerance_percent_state: TolerancePercentState,
    pub tolerance_percent_input: TolerancePercentInput,
}

impl Default for ColorMeanMatchForm {
    fn default() -> Self {
        Self {
            roi_x: String::new(),
            roi_y: String::new(),
            roi_width: String::new(),
            roi_height: String::new(),
            target_h_deg: String::new(),
            target_s: String::new(),
            target_v: String::new(),
            tolerance_h_deg: color_tolerance_from_percent(DEFAULT_TOLERANCE_PERCENT)
                .expect("the default percentage is in range")
                .h_deg
                .to_string(),
            tolerance_s: color_tolerance_from_percent(DEFAULT_TOLERANCE_PERCENT)
                .expect("the default percentage is in range")
                .s
                .to_string(),
            tolerance_v: color_tolerance_from_percent(DEFAULT_TOLERANCE_PERCENT)
                .expect("the default percentage is in range")
                .v
                .to_string(),
            tolerance_edit_mode: ToleranceEditMode::Simplified,
            tolerance_percent_state: TolerancePercentState::Mapped(DEFAULT_TOLERANCE_PERCENT),
            tolerance_percent_input: TolerancePercentInput::mapped(DEFAULT_TOLERANCE_PERCENT),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorField {
    RoiX,
    RoiY,
    RoiWidth,
    RoiHeight,
    TargetHDeg,
    TargetS,
    TargetV,
    ToleranceHDeg,
    ToleranceS,
    ToleranceV,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormError {
    pub field: ColorField,
    pub message: &'static str,
}

impl ColorMeanMatchForm {
    pub fn from_values(values: &ColorEditorValues) -> Self {
        let mut form = Self {
            roi_x: values.roi.x.to_string(),
            roi_y: values.roi.y.to_string(),
            roi_width: values.roi.width.to_string(),
            roi_height: values.roi.height.to_string(),
            target_h_deg: values.target_h_deg.to_string(),
            target_s: values.target_s.to_string(),
            target_v: values.target_v.to_string(),
            tolerance_h_deg: values.tolerance_h_deg.to_string(),
            tolerance_s: values.tolerance_s.to_string(),
            tolerance_v: values.tolerance_v.to_string(),
            ..Self::default()
        };
        form.refresh_tolerance_percent_state();
        form
    }

    pub fn edit_values(&self) -> Result<ColorEditorValues, FormError> {
        Ok(ColorEditorValues {
            roi: self.roi()?,
            target_h_deg: parse_finite(&self.target_h_deg, ColorField::TargetHDeg)?.get(),
            target_s: parse_finite(&self.target_s, ColorField::TargetS)?.get(),
            target_v: parse_finite(&self.target_v, ColorField::TargetV)?.get(),
            tolerance_h_deg: parse_finite(&self.tolerance_h_deg, ColorField::ToleranceHDeg)?.get(),
            tolerance_s: parse_finite(&self.tolerance_s, ColorField::ToleranceS)?.get(),
            tolerance_v: parse_finite(&self.tolerance_v, ColorField::ToleranceV)?.get(),
        })
    }

    pub fn edit_request(&self, stage_id: StageId) -> Result<EditRequest, FormError> {
        Ok(EditRequest::UpdateColor {
            stage_id,
            values: self.edit_values()?,
        })
    }

    #[cfg(test)]
    pub fn from_parameters(parameters: &ParameterValue) -> Option<Self> {
        let root = object(parameters)?;
        let roi = object(field(root, "roi")?)?;
        let target = object(field(root, "target")?)?;
        let tolerance = object(field(root, "tolerance")?)?;
        let tolerance_h_deg = float_text(field(tolerance, "h_deg")?)?;
        let tolerance_s = float_text(field(tolerance, "s")?)?;
        let tolerance_v = float_text(field(tolerance, "v")?)?;
        let tolerance_percent_state = [
            tolerance_h_deg.parse().ok(),
            tolerance_s.parse().ok(),
            tolerance_v.parse().ok(),
        ];
        let tolerance_percent_state = match tolerance_percent_state {
            [Some(h_deg), Some(s), Some(v)] => {
                color_tolerance_percent(ColorTolerance { h_deg, s, v })
                    .map_or(TolerancePercentState::Custom, TolerancePercentState::Mapped)
            }
            _ => TolerancePercentState::Custom,
        };
        let tolerance_percent_input = match tolerance_percent_state {
            TolerancePercentState::Mapped(percent) => TolerancePercentInput::mapped(percent),
            TolerancePercentState::Custom => TolerancePercentInput::custom(),
        };
        Some(Self {
            roi_x: float_text(field(roi, "x")?)?,
            roi_y: float_text(field(roi, "y")?)?,
            roi_width: float_text(field(roi, "width")?)?,
            roi_height: float_text(field(roi, "height")?)?,
            target_h_deg: float_text(field(target, "h_deg")?)?,
            target_s: float_text(field(target, "s")?)?,
            target_v: float_text(field(target, "v")?)?,
            tolerance_h_deg,
            tolerance_s,
            tolerance_v,
            tolerance_edit_mode: ToleranceEditMode::Simplified,
            tolerance_percent_state,
            tolerance_percent_input,
        })
    }

    pub fn set_tolerance_edit_mode(&mut self, mode: ToleranceEditMode) {
        self.tolerance_edit_mode = mode;
    }

    pub fn set_tolerance_percent(&mut self, percent: u8) -> bool {
        let Some(mapped) = color_tolerance_from_percent(percent) else {
            return false;
        };
        self.tolerance_h_deg = mapped.h_deg.to_string();
        self.tolerance_s = mapped.s.to_string();
        self.tolerance_v = mapped.v.to_string();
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
            self.tolerance_h_deg.parse::<f64>(),
            self.tolerance_s.parse::<f64>(),
            self.tolerance_v.parse::<f64>(),
        ) {
            (Ok(h_deg), Ok(s), Ok(v)) => color_tolerance_percent(ColorTolerance { h_deg, s, v })
                .map_or(TolerancePercentState::Custom, TolerancePercentState::Mapped),
            _ => TolerancePercentState::Custom,
        };
        self.tolerance_percent_input = match self.tolerance_percent_state {
            TolerancePercentState::Mapped(percent) => TolerancePercentInput::mapped(percent),
            TolerancePercentState::Custom => TolerancePercentInput::custom(),
        };
    }

    pub(super) fn set_roi(&mut self, roi: crate::gui::preview_geometry::NormalizedRect) {
        self.roi_x = roi.x.to_string();
        self.roi_y = roi.y.to_string();
        self.roi_width = roi.width.to_string();
        self.roi_height = roi.height.to_string();
    }

    pub(super) fn roi(&self) -> Result<crate::domain::geometry::NormalizedRoi, FormError> {
        Ok(crate::domain::geometry::NormalizedRoi {
            x: parse_finite(&self.roi_x, ColorField::RoiX)?.get(),
            y: parse_finite(&self.roi_y, ColorField::RoiY)?.get(),
            width: parse_finite(&self.roi_width, ColorField::RoiWidth)?.get(),
            height: parse_finite(&self.roi_height, ColorField::RoiHeight)?.get(),
        })
    }

    pub(super) fn set_target(&mut self, h_deg: f64, s: f64, v: f64) {
        self.target_h_deg = h_deg.to_string();
        self.target_s = s.to_string();
        self.target_v = v.to_string();
    }

    #[cfg(test)]
    pub fn parameters(&self) -> Result<ParameterValue, FormError> {
        let value = |text: &str, field| parse_finite(text, field).map(ParameterValue::Float64);
        Ok(ParameterValue::Object(vec![
            (
                "roi".into(),
                ParameterValue::Object(vec![
                    ("x".into(), value(&self.roi_x, ColorField::RoiX)?),
                    ("y".into(), value(&self.roi_y, ColorField::RoiY)?),
                    (
                        "width".into(),
                        value(&self.roi_width, ColorField::RoiWidth)?,
                    ),
                    (
                        "height".into(),
                        value(&self.roi_height, ColorField::RoiHeight)?,
                    ),
                ]),
            ),
            (
                "target".into(),
                ParameterValue::Object(vec![
                    (
                        "h_deg".into(),
                        value(&self.target_h_deg, ColorField::TargetHDeg)?,
                    ),
                    ("s".into(), value(&self.target_s, ColorField::TargetS)?),
                    ("v".into(), value(&self.target_v, ColorField::TargetV)?),
                ]),
            ),
            (
                "tolerance".into(),
                ParameterValue::Object(vec![
                    (
                        "h_deg".into(),
                        value(&self.tolerance_h_deg, ColorField::ToleranceHDeg)?,
                    ),
                    (
                        "s".into(),
                        value(&self.tolerance_s, ColorField::ToleranceS)?,
                    ),
                    (
                        "v".into(),
                        value(&self.tolerance_v, ColorField::ToleranceV)?,
                    ),
                ]),
            ),
        ]))
    }

    #[cfg(test)]
    pub fn replace_parameters(&self, stage_id: StageId) -> Result<DraftMutation, FormError> {
        Ok(DraftMutation::ReplaceStageParameters {
            stage_id,
            parameters: self.parameters()?,
        })
    }

    #[cfg(test)]
    pub fn replace_definition(&self, stage_id: StageId) -> Result<DraftMutation, FormError> {
        Ok(DraftMutation::ReplaceStageDefinition {
            stage_id,
            operator_id: OperatorId::new(COLOR_MEAN_MATCH_OPERATOR_ID)
                .expect("the v1 operator id is valid"),
            parameters: self.parameters()?,
        })
    }

    #[cfg(test)]
    pub fn insert(
        &self,
        stage_id: StageId,
        before_stage_id: Option<StageId>,
    ) -> Result<DraftMutation, FormError> {
        Ok(DraftMutation::InsertStage {
            before_stage_id,
            stage: StageConfig {
                stage_id,
                display_name: "Color mean match".into(),
                operator_id: OperatorId::new(COLOR_MEAN_MATCH_OPERATOR_ID)
                    .expect("the v1 operator id is valid"),
                enabled: true,
                parameters: self.parameters()?,
            },
        })
    }
}

#[cfg(test)]
pub fn generate_stage_id(snapshot: &DraftConfigSnapshot) -> StageId {
    generate_stage_id_from(snapshot.stages.iter().map(|stage| stage.stage_id.as_str()))
}

#[cfg(test)]
pub fn generate_stage_id_from<'a>(existing: impl IntoIterator<Item = &'a str>) -> StageId {
    let existing = existing
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let base = COLOR_MEAN_MATCH_OPERATOR_ID;
    if !existing.contains(base) {
        return StageId::new(base).expect("fixed stage id is valid");
    }
    for suffix in 2_u64.. {
        let candidate = format!("{base}_{suffix}");
        if !existing.contains(candidate.as_str()) {
            return StageId::new(candidate).expect("generated stage id is valid");
        }
    }
    unreachable!("u64 iteration is unbounded for practical draft sizes")
}

fn parse_finite(text: &str, field: ColorField) -> Result<FiniteF64, FormError> {
    if text.trim() != text || text.is_empty() {
        return Err(FormError {
            field,
            message: "请输入明确的 Float64 数值",
        });
    }
    text.parse::<f64>()
        .ok()
        .and_then(FiniteF64::new)
        .ok_or(FormError {
            field,
            message: "数值必须是有限的 Float64",
        })
}

#[cfg(test)]
fn object(value: &ParameterValue) -> Option<&[(String, ParameterValue)]> {
    match value {
        ParameterValue::Object(fields) => Some(fields),
        _ => None,
    }
}
#[cfg(test)]
fn field<'a>(fields: &'a [(String, ParameterValue)], name: &str) -> Option<&'a ParameterValue> {
    fields
        .iter()
        .find_map(|(key, value)| (key == name).then_some(value))
}
#[cfg(test)]
fn float_text(value: &ParameterValue) -> Option<String> {
    match value {
        ParameterValue::Float64(value) => Some(value.get().to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{domain::id::SchemeId, scheme::DecisionRule};

    fn complete_form() -> ColorMeanMatchForm {
        ColorMeanMatchForm {
            roi_x: "0.1".into(),
            roi_y: "0.2".into(),
            roi_width: "0.3".into(),
            roi_height: "0.4".into(),
            target_h_deg: "120.0".into(),
            target_s: "0.5".into(),
            target_v: "0.6".into(),
            tolerance_h_deg: "10.0".into(),
            tolerance_s: "0.1".into(),
            tolerance_v: "0.2".into(),
            tolerance_edit_mode: ToleranceEditMode::Detailed,
            tolerance_percent_state: TolerancePercentState::Custom,
            tolerance_percent_input: TolerancePercentInput::custom(),
        }
    }

    #[test]
    fn default_prefills_only_recommended_tolerances() {
        let form = ColorMeanMatchForm::default();
        assert_eq!(form.roi_x, "");
        assert_eq!(form.roi_y, "");
        assert_eq!(form.roi_width, "");
        assert_eq!(form.roi_height, "");
        assert_eq!(form.target_h_deg, "");
        assert_eq!(form.target_s, "");
        assert_eq!(form.target_v, "");
        assert_eq!(form.tolerance_h_deg, "15");
        assert_eq!(form.tolerance_s, "0.1");
        assert_eq!(form.tolerance_v, "0.1");
    }

    #[test]
    fn existing_parameters_round_trip_without_replacing_tolerances() {
        let original = complete_form().parameters().unwrap();
        let rebuilt = ColorMeanMatchForm::from_parameters(&original).unwrap();
        assert_eq!(rebuilt.parameters().unwrap(), original);
        assert_eq!(rebuilt.tolerance_h_deg, "10");
        assert_eq!(rebuilt.tolerance_s, "0.1");
        assert_eq!(rebuilt.tolerance_v, "0.2");
    }

    #[test]
    fn tolerance_default_mapped_load_custom_load_and_local_switch_preserve_fields() {
        let default = ColorMeanMatchForm::default();
        assert_eq!(
            default.tolerance_percent_state,
            TolerancePercentState::Mapped(50)
        );
        assert_eq!(default.tolerance_edit_mode, ToleranceEditMode::Simplified);
        let mut mapped = complete_form();
        assert!(mapped.set_tolerance_percent(73));
        let mapped_parameters = mapped.parameters().unwrap();
        let mut loaded = ColorMeanMatchForm::from_parameters(&mapped_parameters).unwrap();
        assert_eq!(
            loaded.tolerance_percent_state,
            TolerancePercentState::Mapped(73)
        );
        assert_eq!(loaded.parameters().unwrap(), mapped_parameters);
        let custom_parameters = complete_form().parameters().unwrap();
        loaded = ColorMeanMatchForm::from_parameters(&custom_parameters).unwrap();
        assert_eq!(
            loaded.tolerance_percent_state,
            TolerancePercentState::Custom
        );
        let before = loaded.parameters().unwrap();
        loaded.set_tolerance_edit_mode(ToleranceEditMode::Detailed);
        loaded.set_tolerance_edit_mode(ToleranceEditMode::Simplified);
        assert_eq!(loaded.parameters().unwrap(), before);
        assert_eq!(before, custom_parameters);
    }

    #[test]
    fn setting_color_tolerance_changes_only_three_mapped_fields() {
        let mut form = complete_form();
        let before = form.clone();
        assert!(form.set_tolerance_percent(80));
        assert_eq!(
            (&form.roi_x, &form.roi_y, &form.roi_width, &form.roi_height),
            (
                &before.roi_x,
                &before.roi_y,
                &before.roi_width,
                &before.roi_height
            )
        );
        assert_eq!(
            (&form.target_h_deg, &form.target_s, &form.target_v),
            (&before.target_h_deg, &before.target_s, &before.target_v)
        );
        assert_eq!(
            (&form.tolerance_h_deg, &form.tolerance_s, &form.tolerance_v),
            (
                &"24".into(),
                &"0.16000000000000003".into(),
                &"0.16000000000000003".into()
            )
        );
        let after_valid = form.clone();
        assert!(!form.set_tolerance_percent(101));
        assert_eq!(form, after_valid);
    }

    #[test]
    fn color_tolerance_integer_input_maps_and_invalid_input_preserves_authority() {
        let mut form = complete_form();
        let authority = (
            form.tolerance_h_deg.clone(),
            form.tolerance_s.clone(),
            form.tolerance_v.clone(),
            form.tolerance_percent_state,
        );
        for invalid in ["", "-1", "+1", "1.5", "abc", "101"] {
            assert!(!form.edit_tolerance_percent(invalid.into()));
            assert_eq!(
                (
                    &form.tolerance_h_deg,
                    &form.tolerance_s,
                    &form.tolerance_v,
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
            assert!(form.tolerance_percent_input.error.is_none());
        }
    }

    #[test]
    fn all_ten_float_fields_are_required_and_finite() {
        assert!(complete_form().parameters().is_ok());
        let mut form = complete_form();
        form.target_v.clear();
        assert_eq!(form.parameters().unwrap_err().field, ColorField::TargetV);
        form.target_v = "NaN".into();
        assert_eq!(form.parameters().unwrap_err().field, ColorField::TargetV);
    }

    #[test]
    fn each_submit_constructs_exactly_one_mutation() {
        let id = StageId::new("stage").unwrap();
        assert!(matches!(
            complete_form().replace_parameters(id),
            Ok(DraftMutation::ReplaceStageParameters { .. })
        ));
    }

    #[test]
    fn local_roi_update_changes_only_form_until_explicit_parameter_mutation() {
        let mut original = complete_form();
        let id = StageId::new("stage").unwrap();
        let roi = crate::gui::preview_geometry::NormalizedRect {
            x: 0.25,
            y: 0.125,
            width: 0.5,
            height: 0.75,
        };
        original.set_roi(roi);
        let mutation = original.replace_parameters(id.clone()).unwrap();
        let DraftMutation::ReplaceStageParameters {
            stage_id,
            parameters,
        } = mutation
        else {
            panic!("ROI replacement must build exactly one parameter mutation");
        };
        assert_eq!(stage_id, id);
        let parsed = crate::scheme::operators::color_mean_match::parse_validated(&parameters);
        assert_eq!(parsed.roi.x, roi.x);
        assert_eq!(parsed.roi.y, roi.y);
        assert_eq!(parsed.roi.width, roi.width);
        assert_eq!(parsed.roi.height, roi.height);
        assert_eq!(parsed.target.h_deg, 120.0);
        assert_eq!(parsed.target.s, 0.5);
        assert_eq!(parsed.target.v, 0.6);
        assert_eq!(parsed.tolerance.h_deg, 10.0);
        assert_eq!(parsed.tolerance.s, 0.1);
        assert_eq!(parsed.tolerance.v, 0.2);
    }

    #[test]
    fn stage_ids_are_legal_unique_and_grow_suffixes_deterministically() {
        assert_eq!(generate_stage_id_from([]).as_str(), "color_mean_match");
        assert_eq!(
            generate_stage_id_from(["color_mean_match"]).as_str(),
            "color_mean_match_2"
        );
        assert_eq!(
            generate_stage_id_from([
                "color_mean_match",
                "color_mean_match_2",
                "color_mean_match_4"
            ])
            .as_str(),
            "color_mean_match_3"
        );
        assert!(StageId::new(generate_stage_id_from(["color_mean_match"]).as_str()).is_ok());
    }

    #[test]
    fn snapshot_generator_uses_all_current_stages() {
        let snapshot = DraftConfigSnapshot {
            editors: Default::default(),
            draft_version: 0,
            scheme_id: SchemeId::new("scheme").unwrap(),
            revision: 1,
            name: "x".into(),
            stages: vec![],
            decision_rule: DecisionRule::AlwaysPass,
        };
        assert_eq!(generate_stage_id(&snapshot).as_str(), "color_mean_match");
    }
}
