use crate::{
    application::authoring::{
        AuthoringContext, AuthoringPreparationFailure, AuthoringService, AuthoringToken,
        ColorAuthoringResult, ColorExtractionFailure, ColorExtractionSource, ColorTargetCandidate,
        PixelBounds, PixelPoint, PreparedColorAuthoring, PreparedShapeAuthoring,
        ShapeAuthoringResult, ShapeCandidatePreview, ShapeExtractionFailure, ShapeExtractionSource,
        ShapeTemplateCandidate,
    },
    domain::id::OperatorId,
    scheme::InspectionSchemeConfig,
};

#[derive(Default)]
pub(crate) struct BuiltinAuthoringAdapter;

impl AuthoringService for BuiltinAuthoringAdapter {
    fn prepare_color(
        &self,
        config: &InspectionSchemeConfig,
        source: &ColorExtractionSource,
    ) -> Result<PreparedColorAuthoring, AuthoringPreparationFailure> {
        let expected_operator_id = OperatorId::new("color_mean_match").expect("static operator id");
        let (stage_id, existing_stage_id, roi) = match source {
            ColorExtractionSource::NewStage { stage_id, roi } => (stage_id.clone(), None, *roi),
            ColorExtractionSource::ExistingStage { stage_id } => {
                let stage = config
                    .stages
                    .iter()
                    .find(|stage| stage.stage_id == *stage_id)
                    .expect("driver checked stage existence");
                if stage.operator_id.as_str() != "color_mean_match" {
                    return Err(AuthoringPreparationFailure::OperatorMismatch {
                        stage_id: stage_id.clone(),
                        actual_operator_id: stage.operator_id.clone(),
                    });
                }
                (
                    stage_id.clone(),
                    Some(stage_id.clone()),
                    crate::scheme::operators::color_mean_match::parse_validated(&stage.parameters)
                        .roi,
                )
            }
        };
        Ok(PreparedColorAuthoring {
            stage_id,
            existing_stage_id,
            expected_operator_id,
            roi,
        })
    }

    fn extract_color(
        &self,
        context: AuthoringContext,
        prepared: PreparedColorAuthoring,
    ) -> ColorAuthoringResult {
        let result = crate::scheme::operators::color_measurement::measure_roi_color(
            &context.frame,
            prepared.roi,
            None,
        );
        match result {
            crate::scheme::operators::color_measurement::ColorMeasurementOutcome::Completed(
                value,
            ) => Ok(ColorTargetCandidate::new(
                AuthoringToken::new(
                    context.mode_session_id,
                    context.draft_version,
                    context.frame.frame_id(),
                    OperatorId::new("color_mean_match").expect("static operator id"),
                    Some(prepared.stage_id),
                ),
                prepared.roi,
                context.frame,
                value.mean_r,
                value.mean_g,
                value.mean_b,
                value.mean_h_deg,
                value.mean_s,
                value.mean_v,
                value.pixel_count,
            )),
            crate::scheme::operators::color_measurement::ColorMeasurementOutcome::Failed(error) => {
                Err(map_color_failure(error))
            }
            crate::scheme::operators::color_measurement::ColorMeasurementOutcome::Cancelled => {
                panic!("uncancellable color extraction was cancelled")
            }
        }
    }

    fn prepare_shape(
        &self,
        config: &InspectionSchemeConfig,
        source: &ShapeExtractionSource,
    ) -> Result<PreparedShapeAuthoring, AuthoringPreparationFailure> {
        let (source_stage_id, roi, preprocessing) = match source {
            ShapeExtractionSource::NewStage {
                search_roi,
                preprocessing,
            } => (None, *search_roi, *preprocessing),
            ShapeExtractionSource::ExistingStage {
                stage_id,
                search_roi,
                preprocessing,
            } => {
                let stage = config
                    .stages
                    .iter()
                    .find(|stage| stage.stage_id == *stage_id)
                    .expect("driver checked stage existence");
                if stage.operator_id.as_str() != "shape_template_match" {
                    return Err(AuthoringPreparationFailure::OperatorMismatch {
                        stage_id: stage_id.clone(),
                        actual_operator_id: stage.operator_id.clone(),
                    });
                }
                (Some(stage_id.clone()), *search_roi, *preprocessing)
            }
        };
        let thresholds = crate::shape::preprocess::EdgeThresholds {
            low: preprocessing.low_threshold,
            high: preprocessing.high_threshold,
        };
        match crate::shape::preprocess::validate_extraction_inputs(roi, thresholds) {
            Ok(()) => Ok(PreparedShapeAuthoring {
                source_stage_id,
                expected_operator_id: OperatorId::new("shape_template_match")
                    .expect("static operator id"),
                roi,
                preprocessing,
            }),
            Err(crate::shape::preprocess::ExtractionError::InvalidRoiEdge) => {
                Err(AuthoringPreparationFailure::InvalidRoi)
            }
            Err(crate::shape::preprocess::ExtractionError::InvalidThresholds) => {
                Err(AuthoringPreparationFailure::InvalidThresholds)
            }
            Err(error) => panic!("logical shape validation returned unrelated error: {error:?}"),
        }
    }

    fn extract_shape(
        &self,
        context: AuthoringContext,
        prepared: PreparedShapeAuthoring,
    ) -> ShapeAuthoringResult {
        let thresholds = crate::shape::preprocess::EdgeThresholds {
            low: prepared.preprocessing.low_threshold,
            high: prepared.preprocessing.high_threshold,
        };
        map_shape(
            crate::shape::preprocess::extract_shape_template(
                &context.frame,
                prepared.roi,
                thresholds,
                None,
            ),
            context,
            prepared,
        )
    }
}

pub(crate) fn map_color_failure(
    error: crate::scheme::operators::color_measurement::ColorMeasurementError,
) -> ColorExtractionFailure {
    use crate::scheme::operators::color_measurement::ColorMeasurementError::*;
    match error {
        InvalidRoiEdge | RoiEdgeOutOfBounds => ColorExtractionFailure::InvalidRoi,
        EmptyRasterizedRoi => ColorExtractionFailure::EmptyRoi,
        ArithmeticOverflow | CoordinateOutOfBounds | PixelCountExceedsI64 => {
            ColorExtractionFailure::ArithmeticOverflow
        }
        NonFiniteResult => ColorExtractionFailure::InvalidColor,
    }
}

pub(crate) fn map_shape(
    outcome: crate::shape::preprocess::ExtractionOutcome,
    context: AuthoringContext,
    prepared: PreparedShapeAuthoring,
) -> ShapeAuthoringResult {
    use crate::shape::{preprocess::ExtractionError, template::TemplateError};
    match outcome {
        crate::shape::preprocess::ExtractionOutcome::Completed(extraction) => {
            Ok(ShapeTemplateCandidate::new(
                AuthoringToken::new(
                    context.mode_session_id,
                    context.draft_version,
                    context.frame.frame_id(),
                    OperatorId::new("shape_template_match").expect("static operator id"),
                    prepared.source_stage_id,
                ),
                prepared.roi,
                prepared.preprocessing,
                ShapeCandidatePreview {
                    canonical_width: u32::from(extraction.template.canonical_width()),
                    canonical_height: u32::from(extraction.template.canonical_height()),
                    edge_points: extraction
                        .template
                        .edge_points()
                        .iter()
                        .map(|p| PixelPoint {
                            x: u32::from(p.x),
                            y: u32::from(p.y),
                        })
                        .collect(),
                    bounds: PixelBounds {
                        min_x: u32::from(extraction.template_bounds.min_x),
                        min_y: u32::from(extraction.template_bounds.min_y),
                        max_x: u32::from(extraction.template_bounds.max_x),
                        max_y: u32::from(extraction.template_bounds.max_y),
                    },
                    edge_count: extraction.edge_count,
                    edge_density: extraction.edge_density,
                    raw_edge_count: extraction.raw_edge_count,
                    border_filtered_edge_count: extraction.border_filtered_edge_count,
                    border_filtered_edge_ratio: extraction.border_filtered_edge_ratio,
                },
                context.frame,
                extraction.template,
            ))
        }
        crate::shape::preprocess::ExtractionOutcome::Cancelled => {
            panic!("uncancellable shape extraction was cancelled")
        }
        crate::shape::preprocess::ExtractionOutcome::Failed(error) => Err(match error {
            ExtractionError::InvalidRoiEdge
            | ExtractionError::RoiEdgeOutOfBounds
            | ExtractionError::EmptyRasterizedRoi => ShapeExtractionFailure::InvalidRoi,
            ExtractionError::InvalidThresholds => ShapeExtractionFailure::InvalidThresholds,
            ExtractionError::NoEdges => ShapeExtractionFailure::NoEdges,
            ExtractionError::TooFewEdges
            | ExtractionError::Template(TemplateError::TooFewEdgePoints) => {
                ShapeExtractionFailure::TooFewEdges
            }
            ExtractionError::TooManyEdges => ShapeExtractionFailure::TooManyEdges,
            ExtractionError::DimensionsExceeded
            | ExtractionError::ArithmeticOverflow
            | ExtractionError::CoordinateOutOfBounds
            | ExtractionError::Template(
                TemplateError::InvalidWidth
                | TemplateError::InvalidHeight
                | TemplateError::PixelCountExceeded
                | TemplateError::TooManyEdgePoints
                | TemplateError::PointOutOfBounds,
            ) => ShapeExtractionFailure::ResourceLimitExceeded,
            ExtractionError::Template(
                TemplateError::PointsNotStrictlyOrdered | TemplateError::IntegrityMismatch,
            ) => ShapeExtractionFailure::ExtractionFailed,
        }),
    }
}
