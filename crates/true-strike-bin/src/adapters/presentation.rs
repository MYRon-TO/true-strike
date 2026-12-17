//! Built-in operator presentation projectors.

use std::sync::Arc;

use crate::{
    application::presentation::{
        OperatorPresentationProjector, OperatorPresentationRegistry, ProductionStageVisualization,
    },
    builtin_operators::{color_mean_match, shape_template_match},
    scheme::StageConfig,
};

struct ColorProjector;
impl OperatorPresentationProjector for ColorProjector {
    fn project(&self, stage: &StageConfig) -> ProductionStageVisualization {
        ProductionStageVisualization::ColorRoi(
            color_mean_match::parse_validated(&stage.parameters).roi,
        )
    }
}

struct ShapeProjector;
impl OperatorPresentationProjector for ShapeProjector {
    fn project(&self, stage: &StageConfig) -> ProductionStageVisualization {
        ProductionStageVisualization::ShapeSearchRoi(
            shape_template_match::parse_validated_search_roi(&stage.parameters),
        )
    }
}

#[must_use]
pub fn builtin_registry() -> OperatorPresentationRegistry {
    OperatorPresentationRegistry::new([
        (
            color_mean_match::descriptor().config.operator_id,
            Arc::new(ColorProjector) as Arc<dyn OperatorPresentationProjector>,
        ),
        (
            shape_template_match::descriptor().config.operator_id,
            Arc::new(ShapeProjector) as Arc<dyn OperatorPresentationProjector>,
        ),
    ])
    .with_editors([
        (
            color_mean_match::descriptor().config.operator_id,
            Arc::new(ColorProjector)
                as Arc<dyn crate::application::editing::OperatorEditingAdapter>,
        ),
        (
            shape_template_match::descriptor().config.operator_id,
            Arc::new(ShapeProjector)
                as Arc<dyn crate::application::editing::OperatorEditingAdapter>,
        ),
    ])
}

use crate::application::editing::{
    AuthoringCandidate, ColorEditorValues, EditRequest, EditorValues, OperatorEditingAdapter,
    ShapeEditorValues, ShapeTemplateSummary,
};
use crate::scheme::{DraftMutation, FiniteF64, InspectionSchemeConfig, ParameterValue};

pub(crate) fn color_parameters(values: &ColorEditorValues) -> Result<ParameterValue, &'static str> {
    let float = |value| {
        FiniteF64::new(value)
            .map(ParameterValue::Float64)
            .ok_or("non-finite color value")
    };
    Ok(ParameterValue::Object(vec![
        (
            "roi".into(),
            ParameterValue::Object(vec![
                ("x".into(), float(values.roi.x)?),
                ("y".into(), float(values.roi.y)?),
                ("width".into(), float(values.roi.width)?),
                ("height".into(), float(values.roi.height)?),
            ]),
        ),
        (
            "target".into(),
            ParameterValue::Object(vec![
                ("h_deg".into(), float(values.target_h_deg)?),
                ("s".into(), float(values.target_s)?),
                ("v".into(), float(values.target_v)?),
            ]),
        ),
        (
            "tolerance".into(),
            ParameterValue::Object(vec![
                ("h_deg".into(), float(values.tolerance_h_deg)?),
                ("s".into(), float(values.tolerance_s)?),
                ("v".into(), float(values.tolerance_v)?),
            ]),
        ),
    ]))
}

impl OperatorEditingAdapter for ColorProjector {
    fn project(&self, stage: &StageConfig) -> EditorValues {
        let parsed = color_mean_match::parse_validated(&stage.parameters);
        EditorValues::Color(ColorEditorValues {
            roi: parsed.roi,
            target_h_deg: parsed.target.h_deg,
            target_s: parsed.target.s,
            target_v: parsed.target.v,
            tolerance_h_deg: parsed.tolerance.h_deg,
            tolerance_s: parsed.tolerance.s,
            tolerance_v: parsed.tolerance.v,
        })
    }
    fn mutation(
        &self,
        config: &InspectionSchemeConfig,
        request: &EditRequest,
        candidate: Option<&AuthoringCandidate>,
    ) -> Result<DraftMutation, &'static str> {
        match request {
            EditRequest::UpdateColor { stage_id, values } => {
                Ok(DraftMutation::ReplaceStageParameters {
                    stage_id: stage_id.clone(),
                    parameters: color_parameters(values)?,
                })
            }
            EditRequest::InsertColor {
                channel_id,
                operator_id,
                stage_id,
                display_name,
                before_stage_id,
                values,
            } => Ok(DraftMutation::InsertStage {
                channel_id: channel_id.clone(),
                before_stage_id: before_stage_id.clone(),
                stage: StageConfig {
                    stage_id: stage_id.clone(),
                    operator_id: operator_id.clone(),
                    display_name: display_name.clone(),
                    enabled: true,
                    parameters: color_parameters(values)?,
                },
            }),
            EditRequest::ConfirmColor { token, channel_id } => {
                let Some(AuthoringCandidate::Color(candidate)) = candidate else {
                    return Err("color candidate missing");
                };
                if candidate.token() != token || token.channel_id() != channel_id {
                    return Err("color candidate source mismatch");
                }
                let stage_id = token.stage_id().ok_or("stage missing")?;
                let stage = config
                    .channels
                    .iter()
                    .filter(|c| &c.channel_id == channel_id)
                    .flat_map(|c| &c.stages)
                    .find(|stage| {
                        &stage.stage_id == stage_id && &stage.operator_id == token.operator_id()
                    })
                    .ok_or("operator mismatch")?;
                let mut parameters = stage.parameters.clone();
                let ParameterValue::Object(fields) = &mut parameters else {
                    return Err("invalid color parameters");
                };
                let target = fields
                    .iter_mut()
                    .find(|(name, _)| name == "target")
                    .ok_or("target missing")?;
                let float = |v| {
                    FiniteF64::new(v)
                        .map(ParameterValue::Float64)
                        .ok_or("invalid target")
                };
                target.1 = ParameterValue::Object(vec![
                    ("h_deg".into(), float(candidate.target_h_deg)?),
                    ("s".into(), float(candidate.target_s)?),
                    ("v".into(), float(candidate.target_v)?),
                ]);
                Ok(DraftMutation::ReplaceStageParameters {
                    stage_id: stage_id.clone(),
                    parameters,
                })
            }
            _ => Err("unsupported color request"),
        }
    }
}

pub(crate) fn shape_values(
    values: ShapeEditorValues,
) -> shape_template_match::authoring::AuthoringValues {
    shape_template_match::authoring::AuthoringValues {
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
    }
}

impl OperatorEditingAdapter for ShapeProjector {
    fn project(&self, stage: &StageConfig) -> EditorValues {
        let Ok(parsed) =
            shape_template_match::authoring::parse_authoring_parameters(&stage.parameters)
        else {
            return EditorValues::Unsupported;
        };
        let matches = parsed.match_parameters;
        EditorValues::Shape(
            ShapeEditorValues {
                search_roi: parsed.search_roi,
                low_threshold: parsed.thresholds.low,
                high_threshold: parsed.thresholds.high,
                maximum_translation_x_px: matches.maximum_translation_x_px,
                maximum_translation_y_px: matches.maximum_translation_y_px,
                maximum_rotation_deg: matches.maximum_rotation_deg,
                maximum_match_distance: matches.maximum_match_distance,
                minimum_edge_coverage: matches.minimum_edge_coverage,
                maximum_missing_ratio: matches.maximum_missing_ratio,
            },
            ShapeTemplateSummary {
                canonical_width: parsed.template.canonical_width(),
                canonical_height: parsed.template.canonical_height(),
                edge_count: parsed.template.element_count(),
            },
        )
    }
    fn mutation(
        &self,
        config: &InspectionSchemeConfig,
        request: &EditRequest,
        candidate: Option<&AuthoringCandidate>,
    ) -> Result<DraftMutation, &'static str> {
        use shape_template_match::authoring;
        match request {
            EditRequest::UpdateShape { stage_id, values } => {
                let stage = config
                    .channels
                    .iter()
                    .flat_map(|c| &c.stages)
                    .find(|stage| &stage.stage_id == stage_id)
                    .ok_or("stage missing")?;
                let parameters =
                    authoring::edit_parameters(&stage.parameters, shape_values(*values))
                        .map_err(|_| "invalid shape parameters")?;
                Ok(DraftMutation::ReplaceStageParameters {
                    stage_id: stage_id.clone(),
                    parameters,
                })
            }
            EditRequest::ConfirmShape {
                channel_id,
                token,
                stage_id,
                display_name,
                values,
            } => {
                let Some(AuthoringCandidate::Shape(candidate)) = candidate else {
                    return Err("shape candidate missing");
                };
                if candidate.token() != token
                    || token.channel_id() != channel_id
                    || token.stage_id().is_some_and(|id| id != stage_id)
                {
                    return Err("shape candidate source mismatch");
                }
                if let Some(source_stage_id) = token.stage_id() {
                    let stage = config
                        .channels
                        .iter()
                        .filter(|c| &c.channel_id == channel_id)
                        .flat_map(|c| &c.stages)
                        .find(|stage| {
                            &stage.stage_id == source_stage_id
                                && &stage.operator_id == token.operator_id()
                        })
                        .ok_or("operator mismatch")?;
                    let parameters = authoring::replace_extracted_template(
                        &stage.parameters,
                        candidate.search_roi,
                        crate::shape::preprocess::EdgeThresholds {
                            low: candidate.preprocessing.low_threshold,
                            high: candidate.preprocessing.high_threshold,
                        },
                        candidate.template(),
                    )
                    .map_err(|_| "invalid shape candidate")?;
                    Ok(DraftMutation::ReplaceStageParameters {
                        stage_id: source_stage_id.clone(),
                        parameters,
                    })
                } else {
                    if values.search_roi != candidate.search_roi
                        || values.low_threshold != candidate.preprocessing.low_threshold
                        || values.high_threshold != candidate.preprocessing.high_threshold
                    {
                        return Err("candidate ROI or thresholds changed");
                    }
                    let parameters = authoring::build_new_parameters(
                        candidate.template(),
                        shape_values(*values),
                    )
                    .map_err(|_| "invalid shape parameters")?;
                    Ok(DraftMutation::InsertStage {
                        channel_id: channel_id.clone(),
                        before_stage_id: None,
                        stage: StageConfig {
                            stage_id: stage_id.clone(),
                            operator_id: token.operator_id().clone(),
                            display_name: display_name.clone(),
                            enabled: true,
                            parameters,
                        },
                    })
                }
            }
            _ => Err("unsupported shape request"),
        }
    }
}

#[cfg(test)]
#[path = "presentation_tests.rs"]
mod tests;
