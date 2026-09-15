//! Non-default, bounded checkpoint diagnostics for qualification tooling.

use true_strike_domain::{
    execution_contracts::CancellationObserver, frame::Frame, geometry::NormalizedRoi,
};

use crate::{
    distance::{self, DistanceOutcome},
    matching::{self, MatchParameters, MatchingOutcome},
    preprocess::{self, EdgeThresholds, ExtractionOutcome},
    template::ShapeTemplate,
};

/// Stable diagnostic checkpoints exposed only with `qualification-support`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Checkpoint {
    RoiRows,
    HorizontalSmoothRows,
    VerticalSmoothRows,
    SobelNmsRows,
    HysteresisQueue,
    BeforeTemplate,
    DistanceForwardRows,
    DistanceReverseRows,
    SearchCandidates,
    ReverseCandidate,
    BeforeOutput,
}

pub fn extract_shape_template_with_checkpoints(
    frame: &Frame,
    roi: NormalizedRoi,
    thresholds: EdgeThresholds,
    cancellation: Option<&CancellationObserver>,
    checkpoint: &mut dyn FnMut(Checkpoint),
) -> ExtractionOutcome {
    preprocess::extract_shape_template_with_hook(
        frame,
        roi,
        thresholds,
        cancellation,
        &mut |value| {
            checkpoint(match value {
                preprocess::PreprocessCheckpoint::RoiRows => Checkpoint::RoiRows,
                preprocess::PreprocessCheckpoint::HorizontalSmoothRows => {
                    Checkpoint::HorizontalSmoothRows
                }
                preprocess::PreprocessCheckpoint::VerticalSmoothRows => {
                    Checkpoint::VerticalSmoothRows
                }
                preprocess::PreprocessCheckpoint::SobelNmsRows => Checkpoint::SobelNmsRows,
                preprocess::PreprocessCheckpoint::HysteresisQueue => Checkpoint::HysteresisQueue,
                preprocess::PreprocessCheckpoint::BeforeTemplate => Checkpoint::BeforeTemplate,
            });
        },
    )
}

pub fn distance_transform_with_checkpoints(
    edges: &[bool],
    width: usize,
    height: usize,
    cancellation: Option<&CancellationObserver>,
    checkpoint: &mut dyn FnMut(Checkpoint),
) -> DistanceOutcome {
    distance::distance_transform_with_hook(edges, width, height, cancellation, &mut |value| {
        checkpoint(match value {
            distance::DistanceCheckpoint::ForwardRows => Checkpoint::DistanceForwardRows,
            distance::DistanceCheckpoint::ReverseRows => Checkpoint::DistanceReverseRows,
        });
    })
}

pub fn match_shape_template_with_checkpoints(
    frame: &Frame,
    roi: NormalizedRoi,
    template: &ShapeTemplate,
    thresholds: EdgeThresholds,
    parameters: MatchParameters,
    cancellation: Option<&CancellationObserver>,
    checkpoint: &mut dyn FnMut(Checkpoint),
) -> MatchingOutcome {
    matching::match_shape_template_with_hook(
        frame,
        roi,
        template,
        thresholds,
        parameters,
        cancellation,
        &mut |value| {
            checkpoint(match value {
                matching::MatchingCheckpoint::SearchCandidates => Checkpoint::SearchCandidates,
                matching::MatchingCheckpoint::ReverseCandidate => Checkpoint::ReverseCandidate,
                matching::MatchingCheckpoint::BeforeOutput => Checkpoint::BeforeOutput,
            });
        },
    )
}
