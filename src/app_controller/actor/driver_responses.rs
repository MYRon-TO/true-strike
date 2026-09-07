//! Response mapping for shape-extraction completion and command sequencing.

use super::*;

pub(crate) fn map_color_failure(
    error: crate::scheme::operators::color_measurement::ColorMeasurementError,
) -> crate::application::authoring::ColorExtractionFailure {
    use crate::application::authoring::ColorExtractionFailure;
    use crate::scheme::operators::color_measurement::ColorMeasurementError;
    match error {
        ColorMeasurementError::InvalidRoiEdge | ColorMeasurementError::RoiEdgeOutOfBounds => {
            ColorExtractionFailure::InvalidRoi
        }
        ColorMeasurementError::EmptyRasterizedRoi => ColorExtractionFailure::EmptyRoi,
        ColorMeasurementError::ArithmeticOverflow
        | ColorMeasurementError::CoordinateOutOfBounds
        | ColorMeasurementError::PixelCountExceedsI64 => ColorExtractionFailure::ArithmeticOverflow,
        ColorMeasurementError::NonFiniteResult => ColorExtractionFailure::InvalidColor,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn shape_completion_response(
    lifecycle: ApplicationLifecycle,
    app_state: &AppState,
    result: crate::shape::preprocess::ExtractionOutcome,
    mode_session_id: crate::domain::id::ModeSessionId,
    draft_version: u64,
    source_stage_id: Option<crate::domain::id::StageId>,
    roi: crate::scheme::NormalizedRoi,
    preprocessing: ShapePreprocessing,
    frame: Arc<crate::domain::frame::Frame>,
) -> ExtractShapeTemplateResponse {
    if lifecycle != ApplicationLifecycle::Running {
        ExtractShapeTemplateResponse::ShuttingDown
    } else if let AppState::EditMode(edit) = app_state {
        if edit.mode_session_id != mode_session_id {
            ExtractShapeTemplateResponse::InvalidMode(invalid_mode(
                AppCommandKind::ExtractShapeTemplate,
                app_state.mode(),
                AppMode::EditMode,
            ))
        } else if edit.draft_version != draft_version {
            ExtractShapeTemplateResponse::DraftVersionConflict {
                expected: draft_version,
                actual: edit.draft_version,
            }
        } else if let Some(stage_id) = &source_stage_id {
            match edit
                .draft_config
                .stages
                .iter()
                .find(|stage| stage.stage_id == *stage_id)
            {
                None => ExtractShapeTemplateResponse::StageNotFound(stage_id.clone()),
                Some(stage) if stage.operator_id.as_str() != "shape_template_match" => {
                    ExtractShapeTemplateResponse::OperatorMismatch {
                        stage_id: stage_id.clone(),
                        actual_operator_id: stage.operator_id.clone(),
                    }
                }
                Some(_) => shape_response(
                    result,
                    mode_session_id,
                    draft_version,
                    source_stage_id,
                    roi,
                    preprocessing,
                    frame,
                ),
            }
        } else {
            shape_response(
                result,
                mode_session_id,
                draft_version,
                source_stage_id,
                roi,
                preprocessing,
                frame,
            )
        }
    } else {
        ExtractShapeTemplateResponse::InvalidMode(invalid_mode(
            AppCommandKind::ExtractShapeTemplate,
            app_state.mode(),
            AppMode::EditMode,
        ))
    }
}

pub(crate) fn shape_response(
    result: crate::shape::preprocess::ExtractionOutcome,
    mode_session_id: crate::domain::id::ModeSessionId,
    draft_version: u64,
    source_stage_id: Option<crate::domain::id::StageId>,
    roi: crate::scheme::NormalizedRoi,
    preprocessing: ShapePreprocessing,
    frame: Arc<crate::domain::frame::Frame>,
) -> ExtractShapeTemplateResponse {
    use crate::shape::{preprocess::ExtractionError, template::TemplateError};
    match result {
        crate::shape::preprocess::ExtractionOutcome::Completed(extraction) => {
            ExtractShapeTemplateResponse::Candidate(
                super::super::super::message::ShapeTemplateCandidate::new(
                    crate::application::authoring::AuthoringToken::new(
                        mode_session_id,
                        draft_version,
                        frame.frame_id(),
                        crate::domain::id::OperatorId::new("shape_template_match")
                            .expect("static operator id"),
                        source_stage_id,
                    ),
                    roi,
                    preprocessing,
                    crate::application::authoring::ShapeCandidatePreview {
                        canonical_width: u32::from(extraction.template.canonical_width()),
                        canonical_height: u32::from(extraction.template.canonical_height()),
                        edge_points: extraction
                            .template
                            .edge_points()
                            .iter()
                            .map(|point| crate::application::authoring::PixelPoint {
                                x: u32::from(point.x),
                                y: u32::from(point.y),
                            })
                            .collect(),
                        bounds: crate::application::authoring::PixelBounds {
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
                    frame,
                    extraction.template,
                ),
            )
        }
        crate::shape::preprocess::ExtractionOutcome::Cancelled => {
            panic!("uncancellable shape extraction was cancelled")
        }
        crate::shape::preprocess::ExtractionOutcome::Failed(error) => match error {
            ExtractionError::InvalidRoiEdge
            | ExtractionError::RoiEdgeOutOfBounds
            | ExtractionError::EmptyRasterizedRoi => ExtractShapeTemplateResponse::InvalidRoi,
            ExtractionError::InvalidThresholds => ExtractShapeTemplateResponse::InvalidThresholds,
            ExtractionError::NoEdges => ExtractShapeTemplateResponse::NoEdges,
            ExtractionError::TooFewEdges => ExtractShapeTemplateResponse::TooFewEdges,
            ExtractionError::TooManyEdges => ExtractShapeTemplateResponse::TooManyEdges,
            ExtractionError::DimensionsExceeded
            | ExtractionError::ArithmeticOverflow
            | ExtractionError::CoordinateOutOfBounds
            | ExtractionError::Template(
                TemplateError::InvalidWidth
                | TemplateError::InvalidHeight
                | TemplateError::PixelCountExceeded
                | TemplateError::TooManyEdgePoints
                | TemplateError::PointOutOfBounds,
            ) => ExtractShapeTemplateResponse::ResourceLimitExceeded,
            ExtractionError::Template(TemplateError::TooFewEdgePoints) => {
                ExtractShapeTemplateResponse::TooFewEdges
            }
            ExtractionError::Template(
                TemplateError::PointsNotStrictlyOrdered | TemplateError::IntegrityMismatch,
            ) => ExtractShapeTemplateResponse::ExtractionFailed,
        },
    }
}

pub(super) fn increment_version(version: u64, exhausted_message: &'static str) -> u64 {
    version.checked_add(1).expect(exhausted_message)
}

pub(crate) fn background_completion(
    completion: Result<InternalMessage, tokio::task::JoinError>,
) -> InternalMessage {
    completion.unwrap_or_else(|error| panic!("background waiting task failed: {error}"))
}

#[cfg(test)]
mod version_tests {
    use super::super::increment_version;

    #[test]
    fn draft_version_and_scheme_revision_exhaustion_are_fatal() {
        for message in ["draft_version exhausted", "scheme revision exhausted"] {
            assert!(std::panic::catch_unwind(|| increment_version(u64::MAX, message)).is_err());
        }
    }
}
