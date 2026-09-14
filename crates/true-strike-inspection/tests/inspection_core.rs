use std::{sync::Arc, time::Duration};

use true_strike_domain::{
    frame::{Frame, Rgb8Image},
    id::{DecisionFieldId, FrameIdGenerator, OperatorId, SchemeId, StageId},
    time::UtcTimestamp,
};
use true_strike_inspection::runtime::{
    cancellation::CancellationTrigger,
    core::inspect,
    operator::{
        ExecutableOperator, OperatorExecutionContext, OperatorExecutionError, OperatorOutcome,
    },
    result::{InspectionCoreOutcome, InspectionDecision, InspectionError, MeasurementUnit},
};
use true_strike_inspection::{
    config::{
        ComparisonOperator, DecisionRule, Expression, ExpressionValue, FiniteF64,
        InspectionSchemeConfig, ParameterValue, StageConfig, decode,
    },
    descriptor::OperatorRegistry,
    operators::color_mean_match,
    plan::build_inspection_plan,
};

fn cancellation_grace_period_fixture() -> Duration {
    Duration::from_secs(10)
}

fn frame(rgb: [u8; 3]) -> Frame {
    let mut pixels = Vec::with_capacity(12);
    for _ in 0..4 {
        pixels.extend_from_slice(&rgb);
    }
    Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(2, 2, pixels).unwrap(),
    )
}

fn documented_config() -> InspectionSchemeConfig {
    decode(include_bytes!(
        "../../../tests/fixtures/config/core_documented_v2.json"
    ))
    .unwrap()
}

fn inspect_config(
    config: &InspectionSchemeConfig,
    frame: &Frame,
    registry: &OperatorRegistry,
) -> InspectionCoreOutcome {
    let plan = build_inspection_plan(config, registry).unwrap();
    let (_, cancellation) = CancellationTrigger::new();
    inspect(frame, &plan, &cancellation)
}

#[test]
fn documented_example_strictly_decodes_builds_and_passes_deterministically() {
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let config = documented_config();
    let image = frame([64, 128, 64]);

    let first = inspect_config(&config, &image, &registry);
    let second = inspect_config(&config, &image, &registry);
    assert_eq!(first, second);

    let InspectionCoreOutcome::Completed(output) = first else {
        panic!("documented example did not complete");
    };
    assert_eq!(output.decision, InspectionDecision::Pass);
    assert_eq!(
        output.visualization,
        true_strike_inspection::runtime::result::Visualization::None
    );
    let InspectionCoreOutcome::Completed(repeated_output) = second else {
        unreachable!()
    };
    assert_eq!(output.stage_outputs, repeated_output.stage_outputs);
    assert_eq!(output.stage_outputs.len(), 1);
    assert_eq!(output.stage_outputs[0].stage_id.as_str(), "color_check");
    assert_eq!(output.measurements.len(), 10);
    assert_eq!(
        output
            .measurements
            .iter()
            .map(|measurement| measurement.field_id.as_str())
            .collect::<Vec<_>>(),
        [
            "mean_r",
            "mean_g",
            "mean_b",
            "mean_h_deg",
            "mean_s",
            "mean_v",
            "delta_h_deg",
            "delta_s",
            "delta_v",
            "pixel_count",
        ]
    );
    assert_eq!(output.measurements[3].unit, MeasurementUnit::Degrees);
    assert_eq!(output.measurements[9].unit, MeasurementUnit::Pixels);
}

#[test]
fn business_fail_is_completed_and_not_execution_failed() {
    let outcome = inspect_config(
        &documented_config(),
        &frame([255, 0, 0]),
        &OperatorRegistry::formal(cancellation_grace_period_fixture()),
    );
    assert!(matches!(
        outcome,
        InspectionCoreOutcome::Completed(output) if output.decision == InspectionDecision::Fail
    ));
}

#[test]
fn empty_disabled_expression_and_multistage_order_are_end_to_end() {
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let mut empty = documented_config();
    empty.stages.clear();
    empty.decision_rule = DecisionRule::AlwaysPass;
    assert!(matches!(
        inspect_config(&empty, &frame([0, 0, 0]), &registry),
        InspectionCoreOutcome::Completed(output) if output.decision == InspectionDecision::Pass
    ));
    empty.decision_rule = DecisionRule::AlwaysFail;
    assert!(matches!(
        inspect_config(&empty, &frame([0, 0, 0]), &registry),
        InspectionCoreOutcome::Completed(output) if output.decision == InspectionDecision::Fail
    ));

    let mut disabled = documented_config();
    disabled.stages[0].enabled = false;
    disabled.decision_rule = DecisionRule::AlwaysPass;
    let InspectionCoreOutcome::Completed(output) =
        inspect_config(&disabled, &frame([64, 128, 64]), &registry)
    else {
        panic!("disabled-stage plan did not complete");
    };
    assert!(output.measurements.is_empty());

    let mut multiple = documented_config();
    let mut second = multiple.stages[0].clone();
    second.stage_id = true_strike_domain::id::StageId::new("color_check_second").unwrap();
    multiple.stages.push(second);
    let InspectionCoreOutcome::Completed(output) =
        inspect_config(&multiple, &frame([64, 128, 64]), &registry)
    else {
        panic!("multi-stage plan did not complete");
    };
    assert_eq!(output.measurements.len(), 20);
    assert!(
        output.measurements[..10]
            .iter()
            .all(|measurement| measurement.stage_id.as_str() == "color_check")
    );
    assert!(
        output.measurements[10..]
            .iter()
            .all(|measurement| measurement.stage_id.as_str() == "color_check_second")
    );
}

struct AlwaysFails;

impl ExecutableOperator for AlwaysFails {
    fn execute(&self, _: OperatorExecutionContext<'_>) -> OperatorOutcome {
        OperatorOutcome::Failed(OperatorExecutionError {
            code: "operator.synthetic_failure.execution.failed".into(),
            diagnostic: "deterministic synthetic failure".into(),
        })
    }
}

fn build_failure(
    _: &true_strike_inspection::config::ParameterValue,
) -> Arc<dyn ExecutableOperator> {
    Arc::new(AlwaysFails)
}

fn failure_registry() -> OperatorRegistry {
    let mut descriptor = color_mean_match::descriptor();
    descriptor.config.operator_id = OperatorId::new("synthetic_failure").unwrap();
    descriptor.build_contract.builder = build_failure;
    descriptor.execution_contract.error_codes.push(
        true_strike_inspection::descriptor::ExecutionErrorDescriptor {
            code: "operator.synthetic_failure.execution.failed".into(),
        },
    );
    for error in &mut descriptor.parameter_error_codes {
        error.code = error
            .code
            .replace("operator.color_mean_match", "operator.synthetic_failure");
    }
    OperatorRegistry::new(vec![descriptor], Duration::from_secs(10))
}

#[test]
fn failed_and_cancelled_are_distinct_end_to_end_and_release_inputs() {
    let mut config = documented_config();
    config.stages[0].operator_id = OperatorId::new("synthetic_failure").unwrap();
    config.decision_rule = DecisionRule::AlwaysPass;
    let image = frame([64, 128, 64]);
    let plan = build_inspection_plan(&config, &failure_registry()).unwrap();
    let (_, observer) = CancellationTrigger::new();
    let failed = inspect(&image, &plan, &observer);
    assert!(matches!(
        failed,
        InspectionCoreOutcome::Failed(InspectionError::OperatorExecutionFailed { ref code, .. })
            if code == "operator.synthetic_failure.execution.failed"
    ));

    let (trigger, observer) = CancellationTrigger::new();
    trigger.cancel();
    let cancelled = inspect(&image, &plan, &observer);
    assert_eq!(cancelled, InspectionCoreOutcome::Cancelled);
    assert_ne!(failed, cancelled);

    // Outcomes own all returned data; dropping the borrowed call inputs after return is valid.
    drop(image);
    drop(plan);
    assert!(matches!(failed, InspectionCoreOutcome::Failed(_)));
}

#[test]
fn formal_registry_contains_the_qualified_operators_with_bounded_cancellation() {
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let descriptors = registry.descriptors().collect::<Vec<_>>();
    assert_eq!(
        descriptors
            .iter()
            .map(|descriptor| descriptor.config.operator_id.as_str())
            .collect::<Vec<_>>(),
        ["color_mean_match", "shape_template_match"]
    );
    assert_eq!(
        descriptors[0].cancellation_contract.max_cancel_latency,
        Duration::from_millis(50)
    );
    assert_eq!(
        descriptors[1].cancellation_contract.max_cancel_latency,
        Duration::from_millis(250)
    );
    assert!(descriptors.iter().all(|descriptor| {
        descriptor.cancellation_contract.max_cancel_latency
            + OperatorRegistry::CORE_CANCELLATION_MARGIN
            < Duration::from_secs(10)
    }));
}

fn shape_frame(width: u32, height: u32, blank: bool) -> Frame {
    let mut pixels = vec![0; width as usize * height as usize * 3];
    if !blank {
        for y in 200..500_u32.min(height) {
            for x in 400..800_u32.min(width) {
                let offset = (y as usize * width as usize + x as usize) * 3;
                pixels[offset..offset + 3].fill(255);
            }
        }
    }
    Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(width, height, pixels).unwrap(),
    )
}

fn shape_config(rule: DecisionRule) -> InspectionSchemeConfig {
    use true_strike_inspection::operators::color_mean_match::NormalizedRoi;
    use true_strike_vision::preprocess::{
        EdgeThresholds, ExtractionOutcome, extract_shape_template,
    };

    let standard = shape_frame(1280, 720, false);
    let ExtractionOutcome::Completed(template) = extract_shape_template(
        &standard,
        NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        EdgeThresholds::default(),
        None,
    ) else {
        panic!("deterministic shape template must extract")
    };
    let f = |value| ParameterValue::Float64(FiniteF64::new(value).unwrap());
    InspectionSchemeConfig {
        scheme_id: SchemeId::new("shape_core").unwrap(),
        revision: 1,
        name: "Shape core".into(),
        stages: vec![StageConfig {
            stage_id: StageId::new("shape").unwrap(),
            display_name: "Shape".into(),
            operator_id: OperatorId::new("shape_template_match").unwrap(),
            enabled: true,
            parameters: ParameterValue::Object(vec![
                (
                    "search_roi".into(),
                    ParameterValue::Object(vec![
                        ("x".into(), f(0.0)),
                        ("y".into(), f(0.0)),
                        ("width".into(), f(1.0)),
                        ("height".into(), f(1.0)),
                    ]),
                ),
                (
                    "template".into(),
                    true_strike_inspection::operators::shape_template_match::encode_template_parameter(&template.template).unwrap(),
                ),
                ("low_threshold".into(), ParameterValue::Int64(112)),
                ("high_threshold".into(), ParameterValue::Int64(224)),
                ("maximum_translation_x_px".into(), ParameterValue::Int64(15)),
                ("maximum_translation_y_px".into(), ParameterValue::Int64(15)),
                ("maximum_rotation_deg".into(), f(5.0)),
                ("maximum_match_distance".into(), f(3.0)),
                ("minimum_edge_coverage".into(), f(0.77)),
                ("maximum_missing_ratio".into(), f(0.23)),
            ]),
        }],
        decision_rule: rule,
    }
}

fn shape_ref(field: &str) -> Expression {
    Expression::StageOutputRef {
        stage_id: StageId::new("shape").unwrap(),
        field_id: DecisionFieldId::new(field).unwrap(),
    }
}

fn float_compare(field: &str, operator: ComparisonOperator, value: f64) -> Expression {
    Expression::Compare {
        operator,
        left: Box::new(shape_ref(field)),
        right: Box::new(Expression::Literal(ExpressionValue::Float64(
            FiniteF64::new(value).unwrap(),
        ))),
    }
}

#[test]
fn formal_shape_plan_accumulates_complete_output_measurements_and_decides_deterministically() {
    let rule = DecisionRule::Expression(Expression::And(vec![
        shape_ref("matched"),
        float_compare("score", ComparisonOperator::Le, 0.0),
        float_compare("edge_coverage", ComparisonOperator::Ge, 1.0),
        float_compare("missing_ratio", ComparisonOperator::Le, 0.0),
    ]));
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let plan = build_inspection_plan(&shape_config(rule), &registry).unwrap();
    let image = shape_frame(1280, 720, false);
    let (_, cancellation) = CancellationTrigger::new();
    let first = inspect(&image, &plan, &cancellation);
    let second = inspect(&image, &plan, &cancellation);
    assert_eq!(first, second);

    let InspectionCoreOutcome::Completed(output) = first else {
        panic!("shape inspection must complete")
    };
    assert_eq!(output.decision, InspectionDecision::Pass);
    let true_strike_inspection::runtime::result::Visualization::Primitives(primitives) =
        &output.visualization
    else {
        panic!("shape visualization primitives expected")
    };
    assert_eq!(primitives.len(), 4);
    assert_eq!(output.stage_outputs.len(), 1);
    assert_eq!(output.stage_outputs[0].stage_id.as_str(), "shape");
    // The full `first == second` assertion above includes every primitive coordinate and ordered stage output.
    assert!(output.defects.is_empty());
    assert_eq!(
        output
            .measurements
            .iter()
            .map(|measurement| measurement.field_id.as_str())
            .collect::<Vec<_>>(),
        [
            "score",
            "translation_x",
            "translation_y",
            "rotation_deg",
            "edge_coverage",
            "missing_ratio",
        ]
    );
    assert!(
        output
            .measurements
            .iter()
            .all(|value| value.stage_id.as_str() == "shape")
    );

    let descriptor = registry
        .descriptors()
        .find(|descriptor| descriptor.config.operator_id.as_str() == "shape_template_match")
        .unwrap();
    assert_eq!(
        descriptor
            .output_contract
            .stage_output_fields
            .iter()
            .map(|field| field.field_id.as_str())
            .collect::<Vec<_>>(),
        [
            "matched",
            "score",
            "translation_x",
            "translation_y",
            "rotation_deg",
            "edge_coverage",
            "missing_ratio",
        ]
    );
}

#[test]
fn formal_shape_plan_evaluates_matched_false_as_business_fail() {
    let config = shape_config(DecisionRule::Expression(shape_ref("matched")));
    let outcome = inspect_config(
        &config,
        &shape_frame(1280, 720, true),
        &OperatorRegistry::formal(cancellation_grace_period_fixture()),
    );
    assert!(matches!(
        outcome,
        InspectionCoreOutcome::Completed(output)
            if output.decision == InspectionDecision::Fail && output.measurements.len() == 6
    ));
}

#[test]
fn formal_shape_failure_and_cancellation_short_circuit_without_completed_output() {
    let plan = build_inspection_plan(
        &shape_config(DecisionRule::Expression(shape_ref("matched"))),
        &OperatorRegistry::formal(cancellation_grace_period_fixture()),
    )
    .unwrap();
    let (_, observer) = CancellationTrigger::new();
    assert!(matches!(
        inspect(&shape_frame(640, 360, false), &plan, &observer),
        InspectionCoreOutcome::Failed(InspectionError::OperatorExecutionFailed { ref code, .. })
            if code == "operator.shape_template_match.execution.preprocessing_failed"
    ));

    let (trigger, observer) = CancellationTrigger::new();
    trigger.cancel();
    assert_eq!(
        inspect(&shape_frame(1280, 720, false), &plan, &observer),
        InspectionCoreOutcome::Cancelled
    );
}

#[path = "inspection_core/shape_combinations.rs"]
mod shape_combinations;
