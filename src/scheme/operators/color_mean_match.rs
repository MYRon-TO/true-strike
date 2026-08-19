//! Parameter and build contracts for the `color_mean_match` operator.

use std::sync::Arc;
use std::time::Duration;

use crate::domain::id::{DecisionFieldId, OperatorId, ParameterFieldId, StageOutputFieldId};
use crate::inspection::operator::{ExecutableOperator, OperatorExecutionContext, OperatorOutcome};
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

#[derive(Clone, Debug)]
pub struct ColorMeanMatchExecutable {
    parameters: ColorMeanMatchParameters,
}

impl ColorMeanMatchExecutable {
    pub fn parameters(&self) -> &ColorMeanMatchParameters {
        &self.parameters
    }
}

impl ExecutableOperator for ColorMeanMatchExecutable {
    fn execute(&self, _context: OperatorExecutionContext<'_>) -> OperatorOutcome {
        panic!("color_mean_match execution is outside parameter-builder scope")
    }
}

/// Constructs the complete descriptor with a caller-supplied, qualification-backed latency.
/// The operator is not added to the formal registry until qualification is complete.
pub fn descriptor(max_cancel_latency: Duration) -> OperatorDescriptor {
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
            max_cancel_latency,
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
        let descriptor = descriptor(Duration::from_millis(1));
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

        let descriptor = descriptor(Duration::from_millis(1));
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
