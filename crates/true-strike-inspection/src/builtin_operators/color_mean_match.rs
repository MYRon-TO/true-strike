//! Parameter and build contracts for the `color_mean_match` operator.

use std::sync::Arc;
use std::time::Duration;

use super::color_measurement::{
    ColorMeasurementOutcome, MeasurementCheckpoint, measure_roi_color_with_hook,
};
use crate::builtin_operators::registry::{
    BuildContract, CancellationContract, CancellationObservationMode, DecisionFieldDescriptor,
    FrameAccess, InputContract, MeasurementDescriptor, OperatorConfigDescriptor,
    OperatorDescriptor, OutputContract, ParameterContract, ParameterErrorDescriptor,
    ParameterField, ParameterSchema, ParameterValidationError, StageOutputFieldDescriptor,
    StageOutputType,
};
use crate::domain::id::{DecisionFieldId, OperatorId, ParameterFieldId, StageOutputFieldId};
use crate::execution_contracts::{ExecutableOperator, OperatorExecutionContext, OperatorOutcome};
use crate::execution_contracts::{
    Measurement, MeasurementUnit, MeasurementValue, StageOutput, StageOutputField,
    StageOutputValue, Visualization,
};
use crate::scheme_config::error::{ParameterPath, ParameterPathSegment};
use crate::scheme_config::model::{ExpressionType, ParameterValue};

pub const OPERATOR_ID: &str = "color_mean_match";
const OUTPUT_TYPE: &str = "color_mean_match.output.v1";
const ERROR_PREFIX: &str = "operator.color_mean_match.parameter.";

/// Targets at or below this value threshold have undefined practical hue.
pub const BLACK_V_THRESHOLD: f64 = 0.08;
/// Targets at or below this saturation threshold have undefined practical hue.
pub const ACHROMATIC_S_THRESHOLD: f64 = 0.10;
/// Recommended initial hue tolerance for newly authored stages.
pub const RECOMMENDED_TOLERANCE_H_DEG: f64 = 15.0;
/// Recommended initial saturation tolerance for newly authored stages.
pub const RECOMMENDED_TOLERANCE_S: f64 = 0.10;
/// Recommended initial value tolerance for newly authored stages.
pub const RECOMMENDED_TOLERANCE_V: f64 = 0.10;

fn target_ignores_hue(target: HsvTarget) -> bool {
    target.v <= BLACK_V_THRESHOLD || target.s <= ACHROMATIC_S_THRESHOLD
}

pub use crate::domain::geometry::NormalizedRoi;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HsvTarget {
    pub h_deg: f64,
    pub s: f64,
    pub v: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HsvTolerance {
    pub h_deg: f64,
    pub s: f64,
    pub v: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorMeanMatchParameters {
    pub roi: NormalizedRoi,
    pub target: HsvTarget,
    pub tolerance: HsvTolerance,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum QualificationCheckpoint {
    BeforeFirstPixel,
    FirstRowInProgress,
    MaximumRowWindow,
    AfterRgbMeans,
    BeforeStageOutput,
}

#[derive(Clone, Debug)]
pub(crate) struct ColorMeanMatchExecutable {
    parameters: ColorMeanMatchParameters,
}

impl ColorMeanMatchExecutable {
    #[cfg(test)]
    fn parameters(&self) -> &ColorMeanMatchParameters {
        &self.parameters
    }

    #[cfg(any(test, feature = "qualification-support"))]
    pub(crate) fn for_qualification(parameters: ColorMeanMatchParameters) -> Self {
        Self { parameters }
    }

    /// Runs the production algorithm while exposing deterministic qualification injection points.
    /// The callback is instrumentation only; cancellation is still observed solely at the
    /// production checkpoints.
    #[cfg(any(test, feature = "qualification-support"))]
    pub(crate) fn execute_for_qualification(
        &self,
        context: OperatorExecutionContext<'_>,
        hook: &mut dyn FnMut(QualificationCheckpoint),
    ) -> OperatorOutcome {
        self.execute_inner(context, hook)
    }

    fn execute_inner(
        &self,
        context: OperatorExecutionContext<'_>,
        hook: &mut dyn FnMut(QualificationCheckpoint),
    ) -> OperatorOutcome {
        let frame = context
            .frame
            .expect("color_mean_match requires a canonical Frame");
        let measurement = measure_roi_color_with_hook(
            frame,
            self.parameters.roi,
            Some(context.cancellation),
            &mut |checkpoint| {
                hook(match checkpoint {
                    MeasurementCheckpoint::BeforeFirstPixel => {
                        QualificationCheckpoint::BeforeFirstPixel
                    }
                    MeasurementCheckpoint::FirstRowInProgress => {
                        QualificationCheckpoint::FirstRowInProgress
                    }
                    MeasurementCheckpoint::MaximumRowWindow => {
                        QualificationCheckpoint::MaximumRowWindow
                    }
                    MeasurementCheckpoint::AfterRgbMeans => QualificationCheckpoint::AfterRgbMeans,
                });
            },
        );
        let measurement = match measurement {
            ColorMeasurementOutcome::Completed(measurement) => measurement,
            ColorMeasurementOutcome::Cancelled => return OperatorOutcome::Cancelled,
            ColorMeasurementOutcome::Failed(error) => {
                panic!("validated color_mean_match ROI measurement failed: {error:?}")
            }
        };
        let mean_r = measurement.mean_r;
        let mean_g = measurement.mean_g;
        let mean_b = measurement.mean_b;
        let mean_h_deg = measurement.mean_h_deg;
        let mean_s = measurement.mean_s;
        let mean_v = measurement.mean_v;
        let raw_h_delta = (mean_h_deg - self.parameters.target.h_deg).abs();
        let delta_h_deg = raw_h_delta.min(360.0 - raw_h_delta);
        let delta_s = (mean_s - self.parameters.target.s).abs();
        let delta_v = (mean_v - self.parameters.target.v).abs();
        let matched = (target_ignores_hue(self.parameters.target)
            || delta_h_deg <= self.parameters.tolerance.h_deg)
            && delta_s <= self.parameters.tolerance.s
            && delta_v <= self.parameters.tolerance.v;
        for value in [
            mean_r,
            mean_g,
            mean_b,
            mean_h_deg,
            mean_s,
            mean_v,
            delta_h_deg,
            delta_s,
            delta_v,
        ] {
            assert!(
                value.is_finite(),
                "color_mean_match produced non-finite output"
            );
        }
        assert!((0.0..=1.0).contains(&mean_r));
        assert!((0.0..=1.0).contains(&mean_g));
        assert!((0.0..=1.0).contains(&mean_b));
        assert!((0.0..360.0).contains(&mean_h_deg));
        assert!((0.0..=1.0).contains(&mean_s));
        assert!((0.0..=1.0).contains(&mean_v));
        assert!((0.0..=180.0).contains(&delta_h_deg));
        assert!((0.0..=1.0).contains(&delta_s));
        assert!((0.0..=1.0).contains(&delta_v));
        hook(QualificationCheckpoint::BeforeStageOutput);
        if context.cancellation.is_cancelled() {
            return OperatorOutcome::Cancelled;
        }
        let pixel_count = measurement.pixel_count;
        completed_outcome(
            context.stage_id,
            matched,
            [
                mean_r,
                mean_g,
                mean_b,
                mean_h_deg,
                mean_s,
                mean_v,
                delta_h_deg,
                delta_s,
                delta_v,
            ],
            pixel_count,
        )
    }
}

impl ExecutableOperator for ColorMeanMatchExecutable {
    fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome {
        self.execute_inner(context, &mut |_| {})
    }
}

fn finite(value: f64) -> crate::execution_contracts::FiniteF64 {
    crate::execution_contracts::FiniteF64::new(value)
        .expect("color_mean_match output must be finite")
}

fn completed_outcome(
    stage_id: &crate::domain::id::StageId,
    matched: bool,
    values: [f64; 9],
    pixel_count: i64,
) -> OperatorOutcome {
    let names = [
        "mean_r",
        "mean_g",
        "mean_b",
        "mean_h_deg",
        "mean_s",
        "mean_v",
        "delta_h_deg",
        "delta_s",
        "delta_v",
    ];
    let mut fields = Vec::with_capacity(11);
    fields.push(StageOutputField {
        field_id: StageOutputFieldId::new("matched").unwrap(),
        value: StageOutputValue::Bool(matched),
    });
    fields.extend(
        names
            .iter()
            .zip(values)
            .map(|(name, value)| StageOutputField {
                field_id: StageOutputFieldId::new(*name).unwrap(),
                value: StageOutputValue::Float64(finite(value)),
            }),
    );
    fields.push(StageOutputField {
        field_id: StageOutputFieldId::new("pixel_count").unwrap(),
        value: StageOutputValue::Int64(pixel_count),
    });

    let mut measurements = Vec::with_capacity(10);
    measurements.extend(names.iter().zip(values).map(|(name, value)| Measurement {
        stage_id: stage_id.clone(),
        field_id: StageOutputFieldId::new(*name).unwrap(),
        value: MeasurementValue::Float64(finite(value)),
        unit: if name.ends_with("h_deg") {
            MeasurementUnit::Degrees
        } else {
            MeasurementUnit::Unitless
        },
    }));
    measurements.push(Measurement {
        stage_id: stage_id.clone(),
        field_id: StageOutputFieldId::new("pixel_count").unwrap(),
        value: MeasurementValue::Int64(pixel_count),
        unit: MeasurementUnit::Pixels,
    });

    OperatorOutcome::Completed {
        output: StageOutput {
            output_type: StageOutputType(OUTPUT_TYPE.into()),
            fields,
        },
        measurements,
        defects: vec![],
        visualization: Visualization::None,
    }
}

pub const MAX_CANCEL_LATENCY: Duration = Duration::from_millis(50);

/// Constructs the qualified formal descriptor.
pub fn descriptor() -> OperatorDescriptor {
    let parameter_contract = parameter_contract();
    let output_contract = output_contract();
    OperatorDescriptor {
        config: OperatorConfigDescriptor {
            operator_id: operator_id(),
            editor_display_name: "ROI 颜色均值匹配".into(),
            editor_capability: Some(crate::scheme_config::OperatorEditorCapability::ColorMeanMatch),
            authoring_capability: Some(
                crate::scheme_config::OperatorAuthoringCapability::ColorTarget,
            ),
            parameter_contract,
            stage_output_type: output_contract.stage_output_type.clone(),
            stage_output_fields: output_contract.stage_output_fields.clone(),
            decision_fields: output_contract.decision_fields.clone(),
        },
        input_contract: InputContract {
            frame_access: FrameAccess::Required,
            prior_outputs: vec![],
            derived_artifacts: vec![],
        },
        output_contract,
        build_contract: BuildContract {
            typed_parameter_type: "ColorMeanMatchParameters",
            executable_operator_type: "ColorMeanMatchExecutable",
            builder: build,
            postconditions: "immutable typed parameters; no external state or runtime input retained",
        },
        execution_contract: crate::builtin_operators::registry::ExecutionContract {
            error_codes: vec![],
            determinism_contract: "fixed ordered RGB accumulation and HSV conversion".into(),
            resource_contract: "constant scalar temporary storage".into(),
        },
        cancellation_contract: CancellationContract {
            observation_mode: CancellationObservationMode::Cooperative,
            checkpoints: vec![
                "before first ROI pixel".into(),
                "after each ROI row".into(),
                "after RGB means".into(),
                "before StageOutput construction".into(),
            ],
            max_work_between_checkpoints:
                "at most MAX_FRAME_WIDTH RGB8 pixels and fixed scalar work".into(),
            max_cancel_latency: MAX_CANCEL_LATENCY,
            cleanup_contract: "discard all uncommitted scalar values and retain no input borrows"
                .into(),
        },
        parameter_error_codes: parameter_error_descriptors(),
        artifact_error_codes: vec![],
    }
}

pub fn parse_validated(value: &ParameterValue) -> ColorMeanMatchParameters {
    let root = object(value);
    let roi = object(member(root, "roi"));
    let target = object(member(root, "target"));
    let tolerance = object(member(root, "tolerance"));
    ColorMeanMatchParameters {
        roi: NormalizedRoi {
            x: number(roi, "x"),
            y: number(roi, "y"),
            width: number(roi, "width"),
            height: number(roi, "height"),
        },
        target: HsvTarget {
            h_deg: number(target, "h_deg"),
            s: number(target, "s"),
            v: number(target, "v"),
        },
        tolerance: HsvTolerance {
            h_deg: number(tolerance, "h_deg"),
            s: number(tolerance, "s"),
            v: number(tolerance, "v"),
        },
    }
}

fn build(value: &ParameterValue) -> Arc<dyn ExecutableOperator> {
    Arc::new(ColorMeanMatchExecutable {
        parameters: parse_validated(value),
    })
}

mod contracts;

use contracts::{
    member, number, object, operator_id, output_contract, parameter_contract,
    parameter_error_descriptors,
};

#[cfg(test)]
#[path = "color_mean_match_tests/parameters.rs"]
pub(crate) mod parameters;

#[cfg(test)]
#[path = "color_mean_match_tests/execution.rs"]
pub(crate) mod execution;

#[cfg(test)]
#[path = "color_mean_match_tests/achromatic.rs"]
pub(crate) mod achromatic;
