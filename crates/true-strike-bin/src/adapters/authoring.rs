use crate::{
    application::authoring::{
        AuthoringToken, ColorAuthoringResult, ColorExtractionFailure, ColorExtractionSource,
        ColorTargetCandidate, PixelBounds, PixelPoint, ShapeAuthoringResult, ShapeCandidatePreview,
        ShapeExtractionFailure, ShapeExtractionSource, ShapeTemplateCandidate,
    },
    builtin_operators::{color_mean_match, shape_template_match},
    domain::id::OperatorId,
    scheme::InspectionSchemeConfig,
};
use true_strike_application::composition::{
    AuthoringContext, AuthoringPreparationFailure, AuthoringService, PreparedColorAuthoring,
    PreparedShapeAuthoring,
};

#[derive(Default)]
pub(crate) struct BuiltinAuthoringAdapter;

impl AuthoringService for BuiltinAuthoringAdapter {
    fn prepare_color(
        &self,
        config: &InspectionSchemeConfig,
        source: &ColorExtractionSource,
    ) -> Result<PreparedColorAuthoring, AuthoringPreparationFailure> {
        let expected_operator_id =
            OperatorId::new(color_mean_match::OPERATOR_ID).expect("static operator id");
        let (stage_id, existing_stage_id, roi) = match source {
            ColorExtractionSource::NewStage { stage_id, roi, .. } => (stage_id.clone(), None, *roi),
            ColorExtractionSource::ExistingStage { stage_id } => {
                let stage = config
                    .channels
                    .iter()
                    .flat_map(|c| &c.stages)
                    .find(|stage| stage.stage_id == *stage_id)
                    .expect("driver checked stage existence");
                if stage.operator_id.as_str() != color_mean_match::OPERATOR_ID {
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
                    context.channel_id,
                    context.frame.frame_id(),
                    OperatorId::new(color_mean_match::OPERATOR_ID).expect("static operator id"),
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
                ..
            } => (None, *search_roi, *preprocessing),
            ShapeExtractionSource::ExistingStage {
                stage_id,
                search_roi,
                preprocessing,
            } => {
                let stage = config
                    .channels
                    .iter()
                    .flat_map(|c| &c.stages)
                    .find(|stage| stage.stage_id == *stage_id)
                    .expect("driver checked stage existence");
                if stage.operator_id.as_str() != shape_template_match::OPERATOR_ID {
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
                expected_operator_id: OperatorId::new(shape_template_match::OPERATOR_ID)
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
    use crate::scheme::operators::color_measurement::ColorMeasurementError;
    match error {
        ColorMeasurementError::InvalidRoiEdge => ColorExtractionFailure::InvalidRoiEdge,
        ColorMeasurementError::RoiEdgeOutOfBounds => ColorExtractionFailure::RoiEdgeOutOfBounds,
        ColorMeasurementError::EmptyRasterizedRoi => ColorExtractionFailure::EmptyRasterizedRoi,
        ColorMeasurementError::ArithmeticOverflow => ColorExtractionFailure::ArithmeticOverflow,
        ColorMeasurementError::CoordinateOutOfBounds => {
            ColorExtractionFailure::CoordinateOutOfBounds
        }
        ColorMeasurementError::PixelCountExceedsI64 => ColorExtractionFailure::PixelCountExceedsI64,
        ColorMeasurementError::NonFiniteResult => ColorExtractionFailure::NonFiniteResult,
    }
}

pub(crate) fn map_shape(
    outcome: crate::shape::preprocess::ExtractionOutcome,
    context: AuthoringContext,
    prepared: PreparedShapeAuthoring,
) -> ShapeAuthoringResult {
    match outcome {
        crate::shape::preprocess::ExtractionOutcome::Completed(extraction) => {
            Ok(ShapeTemplateCandidate::new(
                AuthoringToken::new(
                    context.mode_session_id,
                    context.draft_version,
                    context.channel_id,
                    context.frame.frame_id(),
                    OperatorId::new(shape_template_match::OPERATOR_ID).expect("static operator id"),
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
        crate::shape::preprocess::ExtractionOutcome::Failed(error) => Err(map_shape_failure(error)),
    }
}

pub(crate) fn map_shape_failure(
    error: crate::shape::preprocess::ExtractionError,
) -> ShapeExtractionFailure {
    use crate::shape::{preprocess::ExtractionError, template::TemplateError};
    match error {
        ExtractionError::InvalidThresholds => ShapeExtractionFailure::InvalidThresholds,
        ExtractionError::InvalidRoiEdge => ShapeExtractionFailure::InvalidRoiEdge,
        ExtractionError::RoiEdgeOutOfBounds => ShapeExtractionFailure::RoiEdgeOutOfBounds,
        ExtractionError::EmptyRasterizedRoi => ShapeExtractionFailure::EmptyRasterizedRoi,
        ExtractionError::DimensionsExceeded => ShapeExtractionFailure::DimensionsExceeded,
        ExtractionError::ArithmeticOverflow => ShapeExtractionFailure::ArithmeticOverflow,
        ExtractionError::CoordinateOutOfBounds => ShapeExtractionFailure::CoordinateOutOfBounds,
        ExtractionError::NoEdges => ShapeExtractionFailure::NoEdges,
        ExtractionError::TooFewEdges => ShapeExtractionFailure::TooFewEdges,
        ExtractionError::TooManyEdges => ShapeExtractionFailure::TooManyEdges,
        ExtractionError::Template(TemplateError::InvalidWidth) => {
            ShapeExtractionFailure::TemplateInvalidWidth
        }
        ExtractionError::Template(TemplateError::InvalidHeight) => {
            ShapeExtractionFailure::TemplateInvalidHeight
        }
        ExtractionError::Template(TemplateError::PixelCountExceeded) => {
            ShapeExtractionFailure::TemplatePixelCountExceeded
        }
        ExtractionError::Template(TemplateError::TooFewEdgePoints) => {
            ShapeExtractionFailure::TemplateTooFewEdgePoints
        }
        ExtractionError::Template(TemplateError::TooManyEdgePoints) => {
            ShapeExtractionFailure::TemplateTooManyEdgePoints
        }
        ExtractionError::Template(TemplateError::PointOutOfBounds) => {
            ShapeExtractionFailure::TemplatePointOutOfBounds
        }
        ExtractionError::Template(TemplateError::PointsNotStrictlyOrdered) => {
            ShapeExtractionFailure::TemplatePointsNotStrictlyOrdered
        }
        ExtractionError::Template(TemplateError::IntegrityMismatch) => {
            ShapeExtractionFailure::TemplateIntegrityMismatch
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        scheme::operators::color_measurement::ColorMeasurementError,
        shape::{preprocess::ExtractionError, template::TemplateError},
    };

    #[test]
    fn color_algorithm_failures_map_one_to_one_to_neutral_failures() {
        let cases = [
            (
                ColorMeasurementError::InvalidRoiEdge,
                ColorExtractionFailure::InvalidRoiEdge,
            ),
            (
                ColorMeasurementError::RoiEdgeOutOfBounds,
                ColorExtractionFailure::RoiEdgeOutOfBounds,
            ),
            (
                ColorMeasurementError::EmptyRasterizedRoi,
                ColorExtractionFailure::EmptyRasterizedRoi,
            ),
            (
                ColorMeasurementError::ArithmeticOverflow,
                ColorExtractionFailure::ArithmeticOverflow,
            ),
            (
                ColorMeasurementError::CoordinateOutOfBounds,
                ColorExtractionFailure::CoordinateOutOfBounds,
            ),
            (
                ColorMeasurementError::PixelCountExceedsI64,
                ColorExtractionFailure::PixelCountExceedsI64,
            ),
            (
                ColorMeasurementError::NonFiniteResult,
                ColorExtractionFailure::NonFiniteResult,
            ),
        ];
        for (algorithm, neutral) in cases {
            assert_eq!(map_color_failure(algorithm), neutral);
        }
    }

    #[test]
    fn shape_algorithm_failures_map_one_to_one_to_neutral_failures() {
        let cases = [
            (
                ExtractionError::InvalidThresholds,
                ShapeExtractionFailure::InvalidThresholds,
            ),
            (
                ExtractionError::InvalidRoiEdge,
                ShapeExtractionFailure::InvalidRoiEdge,
            ),
            (
                ExtractionError::RoiEdgeOutOfBounds,
                ShapeExtractionFailure::RoiEdgeOutOfBounds,
            ),
            (
                ExtractionError::EmptyRasterizedRoi,
                ShapeExtractionFailure::EmptyRasterizedRoi,
            ),
            (
                ExtractionError::DimensionsExceeded,
                ShapeExtractionFailure::DimensionsExceeded,
            ),
            (
                ExtractionError::ArithmeticOverflow,
                ShapeExtractionFailure::ArithmeticOverflow,
            ),
            (
                ExtractionError::CoordinateOutOfBounds,
                ShapeExtractionFailure::CoordinateOutOfBounds,
            ),
            (ExtractionError::NoEdges, ShapeExtractionFailure::NoEdges),
            (
                ExtractionError::TooFewEdges,
                ShapeExtractionFailure::TooFewEdges,
            ),
            (
                ExtractionError::TooManyEdges,
                ShapeExtractionFailure::TooManyEdges,
            ),
            (
                ExtractionError::Template(TemplateError::InvalidWidth),
                ShapeExtractionFailure::TemplateInvalidWidth,
            ),
            (
                ExtractionError::Template(TemplateError::InvalidHeight),
                ShapeExtractionFailure::TemplateInvalidHeight,
            ),
            (
                ExtractionError::Template(TemplateError::PixelCountExceeded),
                ShapeExtractionFailure::TemplatePixelCountExceeded,
            ),
            (
                ExtractionError::Template(TemplateError::TooFewEdgePoints),
                ShapeExtractionFailure::TemplateTooFewEdgePoints,
            ),
            (
                ExtractionError::Template(TemplateError::TooManyEdgePoints),
                ShapeExtractionFailure::TemplateTooManyEdgePoints,
            ),
            (
                ExtractionError::Template(TemplateError::PointOutOfBounds),
                ShapeExtractionFailure::TemplatePointOutOfBounds,
            ),
            (
                ExtractionError::Template(TemplateError::PointsNotStrictlyOrdered),
                ShapeExtractionFailure::TemplatePointsNotStrictlyOrdered,
            ),
            (
                ExtractionError::Template(TemplateError::IntegrityMismatch),
                ShapeExtractionFailure::TemplateIntegrityMismatch,
            ),
        ];
        for (algorithm, neutral) in cases {
            assert_eq!(map_shape_failure(algorithm), neutral);
        }
    }

    #[test]
    fn builtin_color_adapter_preserves_real_measurement_values_and_frame_identity() {
        use crate::domain::{
            frame::{Frame, Rgb8Image},
            id::{FrameIdGenerator, ModeSessionIdGenerator, StageId},
            time::UtcTimestamp,
        };

        let frame = std::sync::Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![64, 64, 64]).unwrap(),
        ));
        let frame_id = frame.frame_id();
        let candidate = BuiltinAuthoringAdapter
            .extract_color(
                AuthoringContext {
                    channel_id: crate::domain::id::ChannelId::new("main").unwrap(),
                    mode_session_id: ModeSessionIdGenerator::new().next(),
                    draft_version: 3,
                    frame: frame.clone(),
                },
                PreparedColorAuthoring {
                    stage_id: StageId::new("color").unwrap(),
                    existing_stage_id: Some(StageId::new("color").unwrap()),
                    expected_operator_id: OperatorId::new(color_mean_match::OPERATOR_ID).unwrap(),
                    roi: crate::scheme::NormalizedRoi {
                        x: 0.0,
                        y: 0.0,
                        width: 1.0,
                        height: 1.0,
                    },
                },
            )
            .unwrap();

        assert_eq!(candidate.channel_id().as_str(), "main");
        assert_eq!(candidate.token().frame_id(), frame_id);
        assert_eq!(candidate.mean_r, 64.0 / 255.0);
        assert_eq!(candidate.mean_g, 64.0 / 255.0);
        assert_eq!(candidate.mean_b, 64.0 / 255.0);
        assert_eq!(candidate.target_h_deg, 0.0);
        assert_eq!(candidate.target_s, 0.0);
        assert_eq!(candidate.target_v, 64.0 / 255.0);
        assert_eq!(candidate.pixel_count, 1);
        assert!(std::sync::Arc::ptr_eq(candidate.source_frame(), &frame));
    }
}
