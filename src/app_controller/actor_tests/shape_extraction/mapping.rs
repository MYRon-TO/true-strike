use super::*;
#[test]

fn every_extraction_error_has_the_exact_closed_mapping_and_cancelled_is_fatal() {
    use ExtractShapeTemplateResponse as R;
    let cases = [
        (ExtractionError::InvalidRoiEdge, R::InvalidRoi),
        (ExtractionError::RoiEdgeOutOfBounds, R::InvalidRoi),
        (ExtractionError::EmptyRasterizedRoi, R::InvalidRoi),
        (ExtractionError::InvalidThresholds, R::InvalidThresholds),
        (ExtractionError::NoEdges, R::NoEdges),
        (ExtractionError::TooFewEdges, R::TooFewEdges),
        (ExtractionError::TooManyEdges, R::TooManyEdges),
        (
            ExtractionError::EdgesTouchRoiBoundary,
            R::EdgesTouchRoiBoundary,
        ),
        (
            ExtractionError::DimensionsExceeded,
            R::ResourceLimitExceeded,
        ),
        (
            ExtractionError::ArithmeticOverflow,
            R::ResourceLimitExceeded,
        ),
        (
            ExtractionError::CoordinateOutOfBounds,
            R::ResourceLimitExceeded,
        ),
    ];
    for (error, expected) in cases {
        assert_eq!(response_for(ExtractionOutcome::Failed(error)), expected);
    }
    let template_cases = [
        (TemplateError::InvalidWidth, R::ResourceLimitExceeded),
        (TemplateError::InvalidHeight, R::ResourceLimitExceeded),
        (TemplateError::PixelCountExceeded, R::ResourceLimitExceeded),
        (TemplateError::TooFewEdgePoints, R::TooFewEdges),
        (TemplateError::TooManyEdgePoints, R::ResourceLimitExceeded),
        (TemplateError::PointOutOfBounds, R::ResourceLimitExceeded),
        (TemplateError::PointsNotStrictlyOrdered, R::ExtractionFailed),
        (TemplateError::IntegrityMismatch, R::ExtractionFailed),
    ];
    for (error, expected) in template_cases {
        assert_eq!(
            response_for(ExtractionOutcome::Failed(ExtractionError::Template(error))),
            expected
        );
    }
    assert!(std::panic::catch_unwind(|| response_for(ExtractionOutcome::Cancelled)).is_err());
}
