//! Non-default checkpoint diagnostics for qualification tooling.

use true_strike_domain::execution_contracts::{OperatorExecutionContext, OperatorOutcome};

use crate::builtin_operators::color_mean_match::{
    ColorMeanMatchExecutable, ColorMeanMatchParameters, QualificationCheckpoint,
};

/// Stable color-operator checkpoints exposed only with `qualification-support`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorCheckpoint {
    BeforeFirstPixel,
    FirstRowInProgress,
    MaximumRowWindow,
    AfterRgbMeans,
    BeforeStageOutput,
}

/// Executes the production color algorithm with bounded diagnostic checkpoint observation.
pub fn execute_color_mean_match_with_checkpoints(
    parameters: ColorMeanMatchParameters,
    context: OperatorExecutionContext<'_>,
    checkpoint: &mut dyn FnMut(ColorCheckpoint),
) -> OperatorOutcome {
    ColorMeanMatchExecutable::for_qualification(parameters).execute_for_qualification(
        context,
        &mut |value| {
            checkpoint(match value {
                QualificationCheckpoint::BeforeFirstPixel => ColorCheckpoint::BeforeFirstPixel,
                QualificationCheckpoint::FirstRowInProgress => ColorCheckpoint::FirstRowInProgress,
                QualificationCheckpoint::MaximumRowWindow => ColorCheckpoint::MaximumRowWindow,
                QualificationCheckpoint::AfterRgbMeans => ColorCheckpoint::AfterRgbMeans,
                QualificationCheckpoint::BeforeStageOutput => ColorCheckpoint::BeforeStageOutput,
            });
        },
    )
}
