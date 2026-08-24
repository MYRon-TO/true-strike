//! Parameter and build contracts for the `color_mean_match` operator.

use std::sync::Arc;
use std::time::Duration;

use crate::domain::id::{DecisionFieldId, OperatorId, ParameterFieldId, StageOutputFieldId};
use crate::inspection::operator::{ExecutableOperator, OperatorExecutionContext, OperatorOutcome};
use crate::inspection::result::{
    Measurement, MeasurementUnit, MeasurementValue, StageOutput, StageOutputField,
    StageOutputValue, Visualization,
};
use crate::scheme::error::{ParameterPath, ParameterPathSegment};
use crate::scheme::model::{ExpressionType, ParameterValue};
use crate::scheme::registry::{
    BuildContract, CancellationContract, CancellationObservationMode, DecisionFieldDescriptor,
    FrameAccess, InputContract, MeasurementDescriptor, OperatorConfigDescriptor,
    OperatorDescriptor, OutputContract, ParameterContract, ParameterErrorDescriptor,
    ParameterField, ParameterSchema, ParameterValidationError, StageOutputFieldDescriptor,
    StageOutputType,
};

const OPERATOR_ID: &str = "color_mean_match";
const OUTPUT_TYPE: &str = "color_mean_match.output.v1";
const ERROR_PREFIX: &str = "operator.color_mean_match.parameter.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormalizedRoi {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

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
pub enum QualificationCheckpoint {
    BeforeFirstPixel,
    FirstRowInProgress,
    MaximumRowWindow,
    AfterRgbMeans,
    BeforeStageOutput,
}

#[derive(Clone, Debug)]
pub struct ColorMeanMatchExecutable {
    parameters: ColorMeanMatchParameters,
}

impl ColorMeanMatchExecutable {
    pub fn parameters(&self) -> &ColorMeanMatchParameters {
        &self.parameters
    }

    pub fn for_qualification(parameters: ColorMeanMatchParameters) -> Self {
        Self { parameters }
    }

    /// Runs the production algorithm while exposing deterministic qualification injection points.
    /// The callback is instrumentation only; cancellation is still observed solely at the
    /// production checkpoints.
    pub fn execute_for_qualification(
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
        let image = frame.image();
        let width = u64::from(image.width().get());
        let height = u64::from(image.height().get());
        let roi = self.parameters.roi;
        let left = raster_edge(roi.x, width, f64::floor);
        let top = raster_edge(roi.y, height, f64::floor);
        let right = raster_edge(roi.x + roi.width, width, f64::ceil);
        let bottom = raster_edge(roi.y + roi.height, height, f64::ceil);
        assert!(
            left < right && right <= width,
            "invalid rasterized ROI x bounds"
        );
        assert!(
            top < bottom && bottom <= height,
            "invalid rasterized ROI y bounds"
        );
        let roi_width = right.checked_sub(left).expect("ROI width underflow");
        let roi_height = bottom.checked_sub(top).expect("ROI height underflow");
        let pixel_count = roi_width
            .checked_mul(roi_height)
            .expect("ROI pixel count overflow");
        assert!(pixel_count > 0, "rasterized ROI must not be empty");

        hook(QualificationCheckpoint::BeforeFirstPixel);
        if context.cancellation.is_cancelled() {
            return OperatorOutcome::Cancelled;
        }
        let mut sum_r = 0_u64;
        let mut sum_g = 0_u64;
        let mut sum_b = 0_u64;
        for y in top..bottom {
            for x in left..right {
                let pixel = image
                    .pixel(
                        u32::try_from(x).expect("x coordinate exceeds u32"),
                        u32::try_from(y).expect("y coordinate exceeds u32"),
                    )
                    .expect("rasterized ROI coordinate out of bounds");
                sum_r = sum_r
                    .checked_add(u64::from(pixel[0]))
                    .expect("R sum overflow");
                sum_g = sum_g
                    .checked_add(u64::from(pixel[1]))
                    .expect("G sum overflow");
                sum_b = sum_b
                    .checked_add(u64::from(pixel[2]))
                    .expect("B sum overflow");
                if y == top && x == left {
                    hook(QualificationCheckpoint::FirstRowInProgress);
                }
                if y == bottom - 1 && x == left {
                    hook(QualificationCheckpoint::MaximumRowWindow);
                }
            }
            if context.cancellation.is_cancelled() {
                return OperatorOutcome::Cancelled;
            }
        }

        let denominator = (pixel_count as f64) * 255.0;
        assert!(denominator.is_finite() && denominator > 0.0);
        let mean_r = sum_r as f64 / denominator;
        let mean_g = sum_g as f64 / denominator;
        let mean_b = sum_b as f64 / denominator;
        hook(QualificationCheckpoint::AfterRgbMeans);
        if context.cancellation.is_cancelled() {
            return OperatorOutcome::Cancelled;
        }

        let c_max = mean_r.max(mean_g).max(mean_b);
        let c_min = mean_r.min(mean_g).min(mean_b);
        let delta = c_max - c_min;
        let mean_v = c_max;
        let mean_s = if c_max == 0.0 { 0.0 } else { delta / c_max };
        let mean_h_deg = if delta == 0.0 {
            0.0
        } else if c_max == mean_r {
            60.0 * ((mean_g - mean_b) / delta).rem_euclid(6.0)
        } else if c_max == mean_g {
            60.0 * (((mean_b - mean_r) / delta) + 2.0)
        } else {
            60.0 * (((mean_r - mean_g) / delta) + 4.0)
        };
        let raw_h_delta = (mean_h_deg - self.parameters.target.h_deg).abs();
        let delta_h_deg = raw_h_delta.min(360.0 - raw_h_delta);
        let delta_s = (mean_s - self.parameters.target.s).abs();
        let delta_v = (mean_v - self.parameters.target.v).abs();
        let matched = delta_h_deg <= self.parameters.tolerance.h_deg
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
        let pixel_count = i64::try_from(pixel_count).expect("pixel count exceeds Int64");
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

fn raster_edge(value: f64, dimension: u64, rounding: fn(f64) -> f64) -> u64 {
    let scaled = value * dimension as f64;
    assert!(scaled.is_finite() && scaled >= 0.0, "invalid ROI edge");
    let rounded = rounding(scaled);
    assert!(
        rounded <= dimension as f64,
        "ROI edge exceeds image dimension"
    );
    rounded as u64
}

fn finite(value: f64) -> crate::scheme::FiniteF64 {
    crate::scheme::FiniteF64::new(value).expect("color_mean_match output must be finite")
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
        execution_contract: crate::scheme::registry::ExecutionContract {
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
        editor_display_name: "ROI 颜色均值匹配".into(),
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
