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

fn parameter_contract() -> ParameterContract {
    ParameterContract {
        schema: object_schema(vec![
            field(
                "roi",
                object_schema(vec![
                    float("x"),
                    float("y"),
                    float("width"),
                    float("height"),
                ]),
            ),
            field(
                "target",
                object_schema(vec![float("h_deg"), float("s"), float("v")]),
            ),
            field(
                "tolerance",
                object_schema(vec![float("h_deg"), float("s"), float("v")]),
            ),
        ]),
        validation_rules: vec![validate_relations],
    }
}

fn output_contract() -> OutputContract {
    let fields = [
        ("matched", ExpressionType::Bool),
        ("mean_r", ExpressionType::Float64),
        ("mean_g", ExpressionType::Float64),
        ("mean_b", ExpressionType::Float64),
        ("mean_h_deg", ExpressionType::Float64),
        ("mean_s", ExpressionType::Float64),
        ("mean_v", ExpressionType::Float64),
        ("delta_h_deg", ExpressionType::Float64),
        ("delta_s", ExpressionType::Float64),
        ("delta_v", ExpressionType::Float64),
        ("pixel_count", ExpressionType::Int64),
    ];
    let stage_output_fields = fields
        .iter()
        .map(|(name, value_type)| StageOutputFieldDescriptor {
            field_id: StageOutputFieldId::new(*name).unwrap(),
            value_type: *value_type,
        })
        .collect();
    let decision_fields = [
        "matched",
        "mean_h_deg",
        "mean_s",
        "mean_v",
        "delta_h_deg",
        "delta_s",
        "delta_v",
    ]
    .into_iter()
    .map(|name| DecisionFieldDescriptor {
        field_id: DecisionFieldId::new(name).unwrap(),
        output_field_id: StageOutputFieldId::new(name).unwrap(),
        value_type: if name == "matched" {
            ExpressionType::Bool
        } else {
            ExpressionType::Float64
        },
    })
    .collect();
    let measurements = [
        ("mean_r", "unitless"),
        ("mean_g", "unitless"),
        ("mean_b", "unitless"),
        ("mean_h_deg", "degrees"),
        ("mean_s", "unitless"),
        ("mean_v", "unitless"),
        ("delta_h_deg", "degrees"),
        ("delta_s", "unitless"),
        ("delta_v", "unitless"),
        ("pixel_count", "pixels"),
    ]
    .into_iter()
    .map(|(name, unit)| MeasurementDescriptor {
        field_id: StageOutputFieldId::new(name).unwrap(),
        value_type: if name == "pixel_count" {
            ExpressionType::Int64
        } else {
            ExpressionType::Float64
        },
        unit: unit.into(),
    })
    .collect();
    OutputContract {
        stage_output_type: StageOutputType(OUTPUT_TYPE.into()),
        stage_output_fields,
        decision_fields,
        measurements,
        defects: vec![],
        visualization: vec![],
    }
}

fn validate_relations(value: &ParameterValue) -> Result<(), ParameterValidationError> {
    let parameters = parse_validated(value);
    for (name, value) in [("x", parameters.roi.x), ("y", parameters.roi.y)] {
        if !(0.0..1.0).contains(&value) {
            return Err(error(&["roi", name], "roi_origin_out_of_range"));
        }
    }
    for (name, value) in [
        ("width", parameters.roi.width),
        ("height", parameters.roi.height),
    ] {
        if value <= 0.0 || value > 1.0 {
            return Err(error(&["roi", name], "roi_size_out_of_range"));
        }
    }
    let right = parameters.roi.x + parameters.roi.width;
    let bottom = parameters.roi.y + parameters.roi.height;
    if right > 1.0 || bottom > 1.0 {
        return Err(error(&["roi"], "roi_out_of_bounds"));
    }
    if right <= parameters.roi.x || bottom <= parameters.roi.y {
        return Err(error(&["roi"], "roi_unrepresentable"));
    }
    if !(0.0..360.0).contains(&parameters.target.h_deg) {
        return Err(error(&["target", "h_deg"], "target_h_out_of_range"));
    }
    for (name, value) in [("s", parameters.target.s), ("v", parameters.target.v)] {
        if !(0.0..=1.0).contains(&value) {
            return Err(error(&["target", name], "target_sv_out_of_range"));
        }
    }
    if !(0.0..=180.0).contains(&parameters.tolerance.h_deg) {
        return Err(error(&["tolerance", "h_deg"], "tolerance_h_out_of_range"));
    }
    for (name, value) in [("s", parameters.tolerance.s), ("v", parameters.tolerance.v)] {
        if !(0.0..=1.0).contains(&value) {
            return Err(error(&["tolerance", name], "tolerance_sv_out_of_range"));
        }
    }
    Ok(())
}

fn operator_id() -> OperatorId {
    OperatorId::new(OPERATOR_ID).unwrap()
}
fn object_schema(fields: Vec<ParameterField>) -> ParameterSchema {
    ParameterSchema::Object { fields }
}
fn field(name: &str, schema: ParameterSchema) -> ParameterField {
    ParameterField {
        field_id: ParameterFieldId::new(name).unwrap(),
        required: true,
        schema,
    }
}
fn float(name: &str) -> ParameterField {
    field(
        name,
        ParameterSchema::Float64 {
            minimum: None,
            maximum: None,
        },
    )
}
fn object(value: &ParameterValue) -> &[(String, ParameterValue)] {
    let ParameterValue::Object(value) = value else {
        panic!("validated parameter object expected")
    };
    value
}
fn member<'a>(object: &'a [(String, ParameterValue)], name: &str) -> &'a ParameterValue {
    object
        .iter()
        .find_map(|(key, value)| (key == name).then_some(value))
        .expect("validated required field expected")
}
fn number(object: &[(String, ParameterValue)], name: &str) -> f64 {
    let ParameterValue::Float64(value) = member(object, name) else {
        panic!("validated Float64 expected")
    };
    value.get()
}
fn error(path: &[&str], suffix: &str) -> ParameterValidationError {
    ParameterValidationError {
        path: path.iter().fold(ParameterPath::root(), |path, name| {
            path.with(ParameterPathSegment::Field(
                ParameterFieldId::new(*name).unwrap(),
            ))
        }),
        code: format!("{ERROR_PREFIX}{suffix}"),
        diagnostic: suffix.replace('_', " "),
    }
}
fn parameter_error_descriptors() -> Vec<ParameterErrorDescriptor> {
    [
        "missing_field",
        "unknown_field",
        "invalid_type",
        "non_finite",
        "roi_origin_out_of_range",
        "roi_size_out_of_range",
        "roi_out_of_bounds",
        "roi_unrepresentable",
        "target_h_out_of_range",
        "target_sv_out_of_range",
        "tolerance_h_out_of_range",
        "tolerance_sv_out_of_range",
    ]
    .into_iter()
    .map(|suffix| ParameterErrorDescriptor {
        code: format!("{ERROR_PREFIX}{suffix}"),
        path: ParameterPath::root(),
    })
    .collect()
}

#[cfg(test)]
pub(crate) mod parameters {
    use super::*;
    use crate::scheme::registry::validate_parameters;

    fn f(value: f64) -> ParameterValue {
        ParameterValue::Float64(crate::scheme::FiniteF64::new(value).unwrap())
    }
    fn valid() -> ParameterValue {
        ParameterValue::Object(vec![
            (
                "roi".into(),
                ParameterValue::Object(vec![
                    ("x".into(), f(0.0)),
                    ("y".into(), f(0.0)),
                    ("width".into(), f(1.0)),
                    ("height".into(), f(1.0)),
                ]),
            ),
            (
                "target".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), f(0.0)),
                    ("s".into(), f(0.0)),
                    ("v".into(), f(1.0)),
                ]),
            ),
            (
                "tolerance".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), f(180.0)),
                    ("s".into(), f(1.0)),
                    ("v".into(), f(1.0)),
                ]),
            ),
        ])
    }
    fn validate(value: &ParameterValue) -> Result<(), ParameterValidationError> {
        validate_parameters(&operator_id(), &parameter_contract(), value)
    }
    fn set(value: &mut ParameterValue, group: &str, name: &str, replacement: ParameterValue) {
        let ParameterValue::Object(root) = value else {
            unreachable!()
        };
        let ParameterValue::Object(group_values) =
            &mut root.iter_mut().find(|(key, _)| key == group).unwrap().1
        else {
            unreachable!()
        };
        group_values
            .iter_mut()
            .find(|(key, _)| key == name)
            .unwrap()
            .1 = replacement;
    }
    fn assert_error(value: &ParameterValue, suffix: &str, path: &[&str]) {
        let error = validate(value).unwrap_err();
        assert_eq!(error.code, format!("{ERROR_PREFIX}{suffix}"));
        let expected: Vec<_> = path
            .iter()
            .map(|name| ParameterPathSegment::Field(ParameterFieldId::new(*name).unwrap()))
            .collect();
        assert_eq!(error.path.segments, expected);
    }

    #[test]
    fn stable_range_and_relation_errors_have_exact_paths() {
        for (group, name, replacement, suffix, path) in [
            (
                "roi",
                "x",
                f(1.0),
                "roi_origin_out_of_range",
                vec!["roi", "x"],
            ),
            (
                "roi",
                "y",
                f(-0.1),
                "roi_origin_out_of_range",
                vec!["roi", "y"],
            ),
            (
                "roi",
                "width",
                f(0.0),
                "roi_size_out_of_range",
                vec!["roi", "width"],
            ),
            (
                "roi",
                "height",
                f(1.1),
                "roi_size_out_of_range",
                vec!["roi", "height"],
            ),
            ("roi", "x", f(0.5), "roi_out_of_bounds", vec!["roi"]),
            (
                "target",
                "h_deg",
                f(360.0),
                "target_h_out_of_range",
                vec!["target", "h_deg"],
            ),
            (
                "target",
                "s",
                f(-0.1),
                "target_sv_out_of_range",
                vec!["target", "s"],
            ),
            (
                "target",
                "v",
                f(1.1),
                "target_sv_out_of_range",
                vec!["target", "v"],
            ),
            (
                "tolerance",
                "h_deg",
                f(180.1),
                "tolerance_h_out_of_range",
                vec!["tolerance", "h_deg"],
            ),
            (
                "tolerance",
                "s",
                f(-0.1),
                "tolerance_sv_out_of_range",
                vec!["tolerance", "s"],
            ),
            (
                "tolerance",
                "v",
                f(1.1),
                "tolerance_sv_out_of_range",
                vec!["tolerance", "v"],
            ),
        ] {
            let mut value = valid();
            set(&mut value, group, name, replacement);
            assert_error(&value, suffix, &path);
        }
    }

    #[test]
    fn structural_errors_and_first_error_follow_declaration_order() {
        let mut value = valid();
        let ParameterValue::Object(root) = &mut value else {
            unreachable!()
        };
        let ParameterValue::Object(roi) = &mut root[0].1 else {
            unreachable!()
        };
        roi.remove(0);
        roi.push(("extra".into(), f(0.0)));
        assert_error(&value, "missing_field", &["roi", "x"]);
        let mut value = valid();
        set(&mut value, "roi", "x", ParameterValue::Int64(0));
        assert_error(&value, "invalid_type", &["roi", "x"]);
        let mut value = valid();
        let ParameterValue::Object(root) = &mut value else {
            unreachable!()
        };
        root.push(("extra".into(), f(0.0)));
        assert_error(&value, "unknown_field", &[]);

        let mut value = valid();
        set(&mut value, "roi", "x", f(-0.1));
        set(&mut value, "roi", "width", f(0.0));
        assert_error(&value, "roi_origin_out_of_range", &["roi", "x"]);
    }

    #[test]
    fn boundaries_build_an_immutable_typed_executable() {
        let value = valid();
        validate(&value).unwrap();
        let parsed = parse_validated(&value);
        assert_eq!(parsed.roi.width, 1.0);
        let executable = ColorMeanMatchExecutable { parameters: parsed };
        assert_eq!(executable.parameters().tolerance.h_deg, 180.0);
        let descriptor = descriptor();
        assert_eq!(
            descriptor.input_contract.frame_access,
            FrameAccess::Required
        );
        assert_eq!(descriptor.output_contract.decision_fields.len(), 7);
        assert_eq!(descriptor.output_contract.measurements.len(), 10);
        assert!(descriptor.output_contract.defects.is_empty());
        assert!(descriptor.output_contract.visualization.is_empty());
        assert_eq!(descriptor.parameter_error_codes.len(), 12);
        assert!(
            descriptor
                .parameter_error_codes
                .iter()
                .any(|error| { error.code == "operator.color_mean_match.parameter.non_finite" })
        );

        let mut upper_bound = valid();
        set(&mut upper_bound, "roi", "x", f(0.5));
        set(&mut upper_bound, "roi", "width", f(0.5));
        set(&mut upper_bound, "target", "h_deg", f(359.999_999));
        set(&mut upper_bound, "target", "s", f(1.0));
        set(&mut upper_bound, "target", "v", f(0.0));
        set(&mut upper_bound, "tolerance", "h_deg", f(0.0));
        set(&mut upper_bound, "tolerance", "s", f(0.0));
        set(&mut upper_bound, "tolerance", "v", f(0.0));
        validate(&upper_bound).unwrap();
    }

    #[test]
    fn positive_size_lost_in_float_addition_is_rejected() {
        let mut value = valid();
        set(&mut value, "roi", "x", f(0.9999999999999999));
        set(&mut value, "roi", "width", f(f64::MIN_POSITIVE));
        assert_error(&value, "roi_unrepresentable", &["roi"]);
    }

    #[test]
    fn finite_value_boundary_rejects_non_finite_before_operator_validation() {
        assert!(crate::scheme::FiniteF64::new(f64::NAN).is_none());
        assert!(crate::scheme::FiniteF64::new(f64::INFINITY).is_none());
        assert!(crate::scheme::FiniteF64::new(f64::NEG_INFINITY).is_none());

        let descriptor = descriptor();
        assert!(
            descriptor
                .parameter_error_codes
                .iter()
                .any(|error| { error.code == "operator.color_mean_match.parameter.non_finite" })
        );
        // ParameterValue::Float64 contains FiniteF64, so the declared operator
        // error is intentionally unreachable after this upstream type boundary.
        assert!(matches!(f(0.0), ParameterValue::Float64(_)));
    }
}

#[cfg(test)]
pub(crate) mod execution {
    use super::*;
    use crate::domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, StageId},
        time::UtcTimestamp,
    };
    use crate::inspection::{
        cancellation::CancellationTrigger,
        operator::{ArtifactProvider, OperatorExecutionContext},
        result::StageOutputValue,
    };

    struct NoArtifacts;
    impl ArtifactProvider for NoArtifacts {}

    fn parameters(
        target: HsvTarget,
        tolerance: HsvTolerance,
        roi: NormalizedRoi,
    ) -> ColorMeanMatchExecutable {
        ColorMeanMatchExecutable {
            parameters: ColorMeanMatchParameters {
                roi,
                target,
                tolerance,
            },
        }
    }

    fn frame(width: u32, height: u32, pixels: Vec<u8>) -> Frame {
        Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(0, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(width, height, pixels).unwrap(),
        )
    }

    fn execute(
        executable: &ColorMeanMatchExecutable,
        frame: &Frame,
        cancelled: bool,
    ) -> OperatorOutcome {
        let (trigger, observer) = CancellationTrigger::new();
        if cancelled {
            trigger.cancel();
        }
        let stage_id = StageId::new("color").unwrap();
        let mut artifacts = NoArtifacts;
        executable.execute(OperatorExecutionContext {
            stage_id: &stage_id,
            frame: Some(frame),
            prior_outputs: &[],
            artifacts: &mut artifacts,
            cancellation: &observer,
        })
    }

    fn float_field(outcome: &OperatorOutcome, name: &str) -> f64 {
        let OperatorOutcome::Completed { output, .. } = outcome else {
            panic!("completed outcome expected")
        };
        let StageOutputValue::Float64(value) = &output
            .fields
            .iter()
            .find(|field| field.field_id.as_str() == name)
            .unwrap()
            .value
        else {
            panic!("float field expected")
        };
        value.get()
    }

    #[test]
    fn primary_colors_and_gray_follow_exact_hsv_branches() {
        for (rgb, expected) in [
            ([0, 0, 0], [0.0, 0.0, 0.0]),
            ([255, 255, 255], [0.0, 0.0, 1.0]),
            ([255, 0, 0], [0.0, 1.0, 1.0]),
            ([0, 255, 0], [120.0, 1.0, 1.0]),
            ([0, 0, 255], [240.0, 1.0, 1.0]),
            ([128, 128, 128], [0.0, 0.0, 128.0 / 255.0]),
        ] {
            let image = frame(1, 1, rgb.to_vec());
            let executable = parameters(
                HsvTarget {
                    h_deg: expected[0],
                    s: expected[1],
                    v: expected[2],
                },
                HsvTolerance {
                    h_deg: 0.0,
                    s: 0.0,
                    v: 0.0,
                },
                NormalizedRoi {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
            );
            let outcome = execute(&executable, &image, false);
            assert_eq!(float_field(&outcome, "mean_h_deg"), expected[0]);
            assert_eq!(float_field(&outcome, "mean_s"), expected[1]);
            assert_eq!(float_field(&outcome, "mean_v"), expected[2]);
            let OperatorOutcome::Completed { output, .. } = outcome else {
                unreachable!()
            };
            assert_eq!(output.fields[0].value, StageOutputValue::Bool(true));
        }
    }

    #[test]
    fn roi_rounding_output_order_units_and_inclusive_circular_tolerance_are_stable() {
        let image = frame(
            3,
            2,
            vec![
                255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 255, 255, 255,
            ],
        );
        let executable = parameters(
            HsvTarget {
                h_deg: 359.0,
                s: 1.0,
                v: 1.0,
            },
            HsvTolerance {
                h_deg: 1.0,
                s: 0.0,
                v: 0.0,
            },
            NormalizedRoi {
                x: 0.0,
                y: 0.0,
                width: 0.2,
                height: 0.4,
            },
        );
        let first = execute(&executable, &image, false);
        let second = execute(&executable, &image, false);
        assert_eq!(first, second);
        let OperatorOutcome::Completed {
            output,
            measurements,
            defects,
            visualization,
        } = first
        else {
            unreachable!()
        };
        assert_eq!(output.fields.len(), 11);
        assert_eq!(
            measurements
                .iter()
                .map(|m| m.field_id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "mean_r",
                "mean_g",
                "mean_b",
                "mean_h_deg",
                "mean_s",
                "mean_v",
                "delta_h_deg",
                "delta_s",
                "delta_v",
                "pixel_count"
            ]
        );
        assert_eq!(measurements[3].unit, MeasurementUnit::Degrees);
        assert_eq!(measurements[9].unit, MeasurementUnit::Pixels);
        assert!(measurements.iter().all(|m| m.stage_id.as_str() == "color"));
        assert!(defects.is_empty());
        assert_eq!(visualization, Visualization::None);
        assert_eq!(output.fields[0].value, StageOutputValue::Bool(true));
        assert_eq!(output.fields[10].value, StageOutputValue::Int64(1));
    }

    #[test]
    fn low_saturation_still_compares_hue_and_cancellation_publishes_nothing() {
        let image = frame(1, 1, vec![128, 128, 128]);
        let executable = parameters(
            HsvTarget {
                h_deg: 180.0,
                s: 0.0,
                v: 128.0 / 255.0,
            },
            HsvTolerance {
                h_deg: 179.0,
                s: 0.0,
                v: 0.0,
            },
            NormalizedRoi {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
        );
        let outcome = execute(&executable, &image, false);
        let OperatorOutcome::Completed { output, .. } = outcome else {
            unreachable!()
        };
        assert_eq!(output.fields[0].value, StageOutputValue::Bool(false));
        assert_eq!(
            execute(&executable, &image, true),
            OperatorOutcome::Cancelled
        );
    }

    #[test]
    fn full_frame_and_each_edge_roi_rasterize_to_nonempty_in_bounds_regions() {
        let image = frame(4, 4, vec![0; 4 * 4 * 3]);
        for (roi, expected_count) in [
            (
                NormalizedRoi {
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 1.0,
                },
                16,
            ),
            (
                NormalizedRoi {
                    x: 0.0,
                    y: 0.25,
                    width: 0.25,
                    height: 0.5,
                },
                2,
            ),
            (
                NormalizedRoi {
                    x: 0.75,
                    y: 0.25,
                    width: 0.25,
                    height: 0.5,
                },
                2,
            ),
            (
                NormalizedRoi {
                    x: 0.25,
                    y: 0.0,
                    width: 0.5,
                    height: 0.25,
                },
                2,
            ),
            (
                NormalizedRoi {
                    x: 0.25,
                    y: 0.75,
                    width: 0.5,
                    height: 0.25,
                },
                2,
            ),
            (
                NormalizedRoi {
                    x: 0.26,
                    y: 0.26,
                    width: 0.01,
                    height: 0.01,
                },
                1,
            ),
        ] {
            let executable = parameters(
                HsvTarget {
                    h_deg: 0.0,
                    s: 0.0,
                    v: 0.0,
                },
                HsvTolerance {
                    h_deg: 0.0,
                    s: 0.0,
                    v: 0.0,
                },
                roi,
            );
            let OperatorOutcome::Completed { output, .. } = execute(&executable, &image, false)
            else {
                unreachable!()
            };
            assert_eq!(
                output.fields[10].value,
                StageOutputValue::Int64(expected_count)
            );
        }
    }

    #[test]
    fn qualification_injection_points_cancel_through_production_checkpoints() {
        let image = frame(4, 3, vec![127; 4 * 3 * 3]);
        let executable = parameters(
            HsvTarget {
                h_deg: 0.0,
                s: 0.0,
                v: 0.5,
            },
            HsvTolerance {
                h_deg: 180.0,
                s: 1.0,
                v: 1.0,
            },
            NormalizedRoi {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
        );
        for point in [
            QualificationCheckpoint::BeforeFirstPixel,
            QualificationCheckpoint::FirstRowInProgress,
            QualificationCheckpoint::MaximumRowWindow,
            QualificationCheckpoint::AfterRgbMeans,
            QualificationCheckpoint::BeforeStageOutput,
        ] {
            let (trigger, observer) = CancellationTrigger::new();
            let stage_id = StageId::new("qualification").unwrap();
            let mut artifacts = NoArtifacts;
            let mut reached = false;
            let outcome = executable.execute_for_qualification(
                OperatorExecutionContext {
                    stage_id: &stage_id,
                    frame: Some(&image),
                    prior_outputs: &[],
                    artifacts: &mut artifacts,
                    cancellation: &observer,
                },
                &mut |seen| {
                    if seen == point {
                        reached = true;
                        trigger.cancel();
                    }
                },
            );
            assert!(reached);
            assert_eq!(outcome, OperatorOutcome::Cancelled);
        }
    }
}
