//! Pure synchronous orchestration of one immutable inspection plan.

use std::sync::Arc;

use crate::domain::frame::Frame;
use crate::inspection::artifact::TaskArtifactProvider;
use crate::inspection::cancellation::CancellationObserver;
use crate::inspection::operator::{
    BoundPriorOutput, OperatorExecutionContext, OperatorOutcome, assert_output_contract,
};
use crate::inspection::result::{
    InspectionCoreOutcome, InspectionCoreOutput, InspectionDecision, InspectionError, StageOutput,
    StageOutputValue, Visualization,
};
use crate::scheme::model::{ComparisonOperator, ExpressionType, ExpressionValue};
use crate::scheme::plan::{
    BoundDecisionField, ExecutableDecisionRule, ExecutableExpression, InspectionPlan,
};
use crate::scheme::registry::FrameAccess;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CoreBoundary {
    BeforeFirstStage,
    BetweenStages,
    BeforeDecision,
    BeforeCompleted,
}
/// Executes one fixed frame and plan using only task-local state.
pub fn inspect(
    frame: &Frame,
    plan: &InspectionPlan,
    cancellation: &CancellationObserver,
) -> InspectionCoreOutcome {
    inspect_with_boundary_hook(frame, plan, cancellation, |_| {})
}

fn inspect_with_boundary_hook(
    frame: &Frame,
    plan: &InspectionPlan,
    cancellation: &CancellationObserver,
    mut boundary_hook: impl FnMut(CoreBoundary),
) -> InspectionCoreOutcome {
    boundary_hook(CoreBoundary::BeforeFirstStage);
    if cancellation.is_cancelled() {
        return InspectionCoreOutcome::Cancelled;
    }

    let all_keys: Vec<_> = plan
        .executable_stages()
        .iter()
        .flat_map(|stage| stage.artifact_keys().iter().cloned())
        .collect();
    let all_wrapper_errors: Vec<_> = plan
        .executable_stages()
        .iter()
        .flat_map(|stage| stage.artifact_wrapper_error_codes().iter().cloned())
        .collect();
    let mut artifacts = TaskArtifactProvider::new(
        frame,
        plan.artifact_descriptors(),
        cancellation,
        &all_keys,
        &all_wrapper_errors,
    );
    let mut outputs: Vec<Arc<StageOutput>> = Vec::with_capacity(plan.executable_stages().len());
    let mut measurements = Vec::new();
    let mut defects = Vec::new();

    for (stage_index, stage) in plan.executable_stages().iter().enumerate() {
        if stage_index > 0 {
            boundary_hook(CoreBoundary::BetweenStages);
        }
        if cancellation.is_cancelled() {
            return InspectionCoreOutcome::Cancelled;
        }
        assert!(
            !outputs.iter().enumerate().any(|(index, _)| {
                plan.executable_stages()[index].stage_id() == stage.stage_id()
            }),
            "duplicate StageId entered accumulated context"
        );
        let prior_outputs: Vec<_> = stage
            .prior_outputs()
            .iter()
            .map(|binding| {
                let output = outputs
                    .get(binding.executable_stage_index)
                    .expect("bound prior output is missing at runtime");
                assert_eq!(
                    plan.executable_stages()[binding.executable_stage_index].stage_id(),
                    &binding.stage_id,
                    "bound prior-output stage changed"
                );
                assert_eq!(
                    &output.output_type, &binding.output_type,
                    "bound prior-output nominal type changed"
                );
                BoundPriorOutput {
                    input_id: binding.input_id.clone(),
                    output: Arc::clone(output),
                }
            })
            .collect();
        let mut stage_artifacts =
            artifacts.stage_view(stage.artifact_keys(), stage.artifact_wrapper_error_codes());
        let outcome = stage.operator().execute(OperatorExecutionContext {
            stage_id: stage.stage_id(),
            frame: match stage.frame_access() {
                FrameAccess::None => None,
                FrameAccess::Required => Some(frame),
            },
            prior_outputs: &prior_outputs,
            artifacts: &mut stage_artifacts,
            cancellation,
        });
        match outcome {
            OperatorOutcome::Completed {
                output,
                measurements: stage_measurements,
                defects: stage_defects,
                visualization,
            } => {
                assert_output_contract(&output, stage.output_contract());
                assert_eq!(
                    &output.output_type,
                    stage.output_type(),
                    "executable stage output type changed"
                );
                assert!(
                    matches!(visualization, Visualization::None),
                    "v1 operators cannot submit visualization primitives"
                );
                assert!(
                    stage_measurements
                        .iter()
                        .all(|value| &value.stage_id == stage.stage_id()),
                    "measurement attributed to the wrong stage"
                );
                assert!(
                    stage_defects
                        .iter()
                        .all(|value| &value.stage_id == stage.stage_id()),
                    "defect attributed to the wrong stage"
                );
                outputs.push(Arc::new(output));
                measurements.extend(stage_measurements);
                defects.extend(stage_defects);
            }
            OperatorOutcome::Failed(error) => {
                return InspectionCoreOutcome::Failed(InspectionError::OperatorExecutionFailed {
                    stage_id: stage.stage_id().clone(),
                    operator_id: stage.operator_id().clone(),
                    code: error.code,
                    diagnostic: error.diagnostic,
                });
            }
            OperatorOutcome::Cancelled => return InspectionCoreOutcome::Cancelled,
        }
    }

    boundary_hook(CoreBoundary::BeforeDecision);

    if cancellation.is_cancelled() {
        return InspectionCoreOutcome::Cancelled;
    }
    let decision = match plan.decision_rule() {
        ExecutableDecisionRule::AlwaysPass => InspectionDecision::Pass,
        ExecutableDecisionRule::AlwaysFail => InspectionDecision::Fail,
        ExecutableDecisionRule::Expression { executable, .. } => {
            match evaluate(executable, &outputs) {
                RuntimeValue::Bool(true) => InspectionDecision::Pass,
                RuntimeValue::Bool(false) => InspectionDecision::Fail,
                _ => panic!("validated decision expression root is not Bool"),
            }
        }
    };
    boundary_hook(CoreBoundary::BeforeCompleted);
    if cancellation.is_cancelled() {
        return InspectionCoreOutcome::Cancelled;
    }
    InspectionCoreOutcome::Completed(InspectionCoreOutput {
        decision,
        measurements,
        defects,
        visualization: Visualization::None,
    })
}

#[derive(Clone, Debug, PartialEq)]
enum RuntimeValue {
    Bool(bool),
    Int64(i64),
    Float64(f64),
    String(String),
}

fn evaluate(expression: &ExecutableExpression, outputs: &[Arc<StageOutput>]) -> RuntimeValue {
    evaluate_with_hook(expression, outputs, &mut |_| {})
}

fn evaluate_with_hook(
    expression: &ExecutableExpression,
    outputs: &[Arc<StageOutput>],
    hook: &mut impl FnMut(&ExecutableExpression),
) -> RuntimeValue {
    hook(expression);
    match expression {
        ExecutableExpression::Literal(value) => literal(value),
        ExecutableExpression::StageOutputRef(binding) => decision_field(binding, outputs),
        ExecutableExpression::Not(value) => {
            RuntimeValue::Bool(!expect_bool(evaluate_with_hook(value, outputs, hook)))
        }
        ExecutableExpression::And(values) => RuntimeValue::Bool(
            values
                .iter()
                .all(|value| expect_bool(evaluate_with_hook(value, outputs, hook))),
        ),
        ExecutableExpression::Or(values) => RuntimeValue::Bool(
            values
                .iter()
                .any(|value| expect_bool(evaluate_with_hook(value, outputs, hook))),
        ),
        ExecutableExpression::Compare {
            operator,
            left,
            right,
        } => {
            let left = evaluate_with_hook(left, outputs, hook);
            let right = evaluate_with_hook(right, outputs, hook);
            RuntimeValue::Bool(compare(*operator, &left, &right))
        }
    }
}

fn literal(value: &ExpressionValue) -> RuntimeValue {
    match value {
        ExpressionValue::Bool(value) => RuntimeValue::Bool(*value),
        ExpressionValue::Int64(value) => RuntimeValue::Int64(*value),
        ExpressionValue::Float64(value) => RuntimeValue::Float64(value.get()),
        ExpressionValue::String(value) => RuntimeValue::String(value.clone()),
    }
}

fn decision_field(binding: &BoundDecisionField, outputs: &[Arc<StageOutput>]) -> RuntimeValue {
    let output = outputs
        .get(binding.executable_stage_index)
        .expect("bound decision output is missing at runtime");
    let field = output
        .fields
        .iter()
        .find(|field| field.field_id == binding.output_field_id)
        .expect("bound decision field is missing at runtime");
    let actual_type = match field.value {
        StageOutputValue::Bool(_) => ExpressionType::Bool,
        StageOutputValue::Int64(_) => ExpressionType::Int64,
        StageOutputValue::Float64(_) => ExpressionType::Float64,
        StageOutputValue::String(_) => ExpressionType::String,
    };
    assert_eq!(
        actual_type, binding.value_type,
        "bound decision field type changed at runtime"
    );
    match &field.value {
        StageOutputValue::Bool(value) => RuntimeValue::Bool(*value),
        StageOutputValue::Int64(value) => RuntimeValue::Int64(*value),
        StageOutputValue::Float64(value) => RuntimeValue::Float64(value.get()),
        StageOutputValue::String(value) => RuntimeValue::String(value.clone()),
    }
}

fn expect_bool(value: RuntimeValue) -> bool {
    let RuntimeValue::Bool(value) = value else {
        panic!("validated logical operand is not Bool")
    };
    value
}

fn compare(operator: ComparisonOperator, left: &RuntimeValue, right: &RuntimeValue) -> bool {
    use ComparisonOperator::{Eq, Ge, Gt, Le, Lt, Ne};
    match (operator, left, right) {
        (Eq, left, right) => left == right,
        (Ne, left, right) => left != right,
        (Lt, RuntimeValue::Int64(left), RuntimeValue::Int64(right)) => left < right,
        (Le, RuntimeValue::Int64(left), RuntimeValue::Int64(right)) => left <= right,
        (Gt, RuntimeValue::Int64(left), RuntimeValue::Int64(right)) => left > right,
        (Ge, RuntimeValue::Int64(left), RuntimeValue::Int64(right)) => left >= right,
        (Lt, RuntimeValue::Float64(left), RuntimeValue::Float64(right)) => left < right,
        (Le, RuntimeValue::Float64(left), RuntimeValue::Float64(right)) => left <= right,
        (Gt, RuntimeValue::Float64(left), RuntimeValue::Float64(right)) => left > right,
        (Ge, RuntimeValue::Float64(left), RuntimeValue::Float64(right)) => left >= right,
        _ => panic!("validated comparison operands changed type at runtime"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::frame::Rgb8Image;
    use crate::domain::id::{FrameIdGenerator, SchemeId};
    use crate::domain::time::UtcTimestamp;
    use crate::inspection::cancellation::CancellationTrigger;
    use crate::scheme::model::{DecisionRule, InspectionSchemeConfig};
    use crate::scheme::plan::build_inspection_plan;
    use crate::scheme::registry::OperatorRegistry;

    fn frame() -> Frame {
        Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(0, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
        )
    }

    fn empty_plan(rule: DecisionRule) -> InspectionPlan {
        build_inspection_plan(
            &InspectionSchemeConfig {
                scheme_id: SchemeId::new("core_test").unwrap(),
                revision: 1,
                name: "Core test".into(),
                stages: vec![],
                decision_rule: rule,
            },
            &OperatorRegistry::formal(),
        )
        .unwrap()
    }

    #[test]
    fn empty_plan_executes_its_explicit_rule_deterministically() {
        let (_, cancellation) = CancellationTrigger::new();
        let pass_plan = empty_plan(DecisionRule::AlwaysPass);
        let fail_plan = empty_plan(DecisionRule::AlwaysFail);
        let expected_pass = InspectionCoreOutcome::Completed(InspectionCoreOutput {
            decision: InspectionDecision::Pass,
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        });
        assert_eq!(inspect(&frame(), &pass_plan, &cancellation), expected_pass);
        assert_eq!(inspect(&frame(), &pass_plan, &cancellation), expected_pass);
        assert!(matches!(
            inspect(&frame(), &fail_plan, &cancellation),
            InspectionCoreOutcome::Completed(InspectionCoreOutput {
                decision: InspectionDecision::Fail,
                ..
            })
        ));
    }

    #[test]
    fn cancellation_before_first_stage_short_circuits_even_an_empty_plan() {
        let (trigger, cancellation) = CancellationTrigger::new();
        trigger.cancel();
        assert_eq!(
            inspect(
                &frame(),
                &empty_plan(DecisionRule::AlwaysPass),
                &cancellation
            ),
            InspectionCoreOutcome::Cancelled
        );
    }

    #[test]
    fn expression_comparison_and_boolean_short_circuit_follow_ast_order() {
        let expression = crate::scheme::model::Expression::And(vec![
            crate::scheme::model::Expression::Compare {
                operator: ComparisonOperator::Eq,
                left: Box::new(crate::scheme::model::Expression::Literal(
                    ExpressionValue::Float64(crate::scheme::model::FiniteF64::new(-0.0).unwrap()),
                )),
                right: Box::new(crate::scheme::model::Expression::Literal(
                    ExpressionValue::Float64(crate::scheme::model::FiniteF64::new(0.0).unwrap()),
                )),
            },
            crate::scheme::model::Expression::Literal(ExpressionValue::Bool(true)),
        ]);
        let (_, cancellation) = CancellationTrigger::new();
        assert!(matches!(
            inspect(
                &frame(),
                &empty_plan(DecisionRule::Expression(expression)),
                &cancellation
            ),
            InspectionCoreOutcome::Completed(InspectionCoreOutput {
                decision: InspectionDecision::Pass,
                ..
            })
        ));
    }

    use crate::domain::id::{DecisionFieldId, OperatorId, StageId, StageOutputFieldId};
    use crate::inspection::operator::{ExecutableOperator, OperatorExecutionError};
    use crate::inspection::result::{
        Measurement, MeasurementUnit, MeasurementValue, StageOutputField,
    };
    use crate::scheme::plan::{BoundPriorOutput as PlanPriorOutput, ExecutableStage};
    use crate::scheme::registry::{OutputContract, StageOutputFieldDescriptor, StageOutputType};
    use std::sync::Mutex;

    #[derive(Clone)]
    enum SyntheticMode {
        Complete(bool),
        Fail,
        Cancel,
    }
    struct SyntheticOperator {
        name: &'static str,
        mode: SyntheticMode,
        log: Arc<Mutex<Vec<&'static str>>>,
        require_prior: bool,
    }
    impl ExecutableOperator for SyntheticOperator {
        fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome {
            self.log.lock().unwrap().push(self.name);
            if self.require_prior {
                assert_eq!(context.prior_outputs.len(), 1);
                assert!(matches!(
                    context.prior_outputs[0].output.fields[0].value,
                    StageOutputValue::Bool(true)
                ));
            }
            match self.mode {
                SyntheticMode::Complete(value) => OperatorOutcome::Completed {
                    output: bool_output(value),
                    measurements: vec![Measurement {
                        stage_id: context.stage_id.clone(),
                        field_id: output_field_id(),
                        value: MeasurementValue::Int64(i64::from(value)),
                        unit: MeasurementUnit::Unitless,
                    }],
                    defects: vec![],
                    visualization: Visualization::None,
                },
                SyntheticMode::Fail => OperatorOutcome::Failed(OperatorExecutionError {
                    code: "operator.synthetic.execution.failed".into(),
                    diagnostic: "synthetic failure".into(),
                }),
                SyntheticMode::Cancel => OperatorOutcome::Cancelled,
            }
        }
    }
    fn output_field_id() -> StageOutputFieldId {
        StageOutputFieldId::new("value").unwrap()
    }
    fn output_type() -> StageOutputType {
        StageOutputType("synthetic.output.v1".into())
    }
    fn bool_output(value: bool) -> StageOutput {
        StageOutput {
            output_type: output_type(),
            fields: vec![StageOutputField {
                field_id: output_field_id(),
                value: StageOutputValue::Bool(value),
            }],
        }
    }
    fn output_contract() -> OutputContract {
        OutputContract {
            stage_output_type: output_type(),
            stage_output_fields: vec![StageOutputFieldDescriptor {
                field_id: output_field_id(),
                value_type: ExpressionType::Bool,
            }],
            decision_fields: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: vec![],
        }
    }
    fn synthetic_stage(
        id: &str,
        name: &'static str,
        mode: SyntheticMode,
        log: Arc<Mutex<Vec<&'static str>>>,
        prior: Option<(usize, &str)>,
    ) -> ExecutableStage {
        let prior_outputs = prior
            .map(|(index, stage)| {
                vec![PlanPriorOutput {
                    input_id: "source".into(),
                    executable_stage_index: index,
                    stage_id: StageId::new(stage).unwrap(),
                    output_type: output_type(),
                    field_id: output_field_id(),
                    field_type: ExpressionType::Bool,
                }]
            })
            .unwrap_or_default();
        ExecutableStage::synthetic(
            StageId::new(id).unwrap(),
            OperatorId::new("synthetic").unwrap(),
            output_contract(),
            Arc::new(SyntheticOperator {
                name,
                mode,
                log,
                require_prior: prior.is_some(),
            }),
            prior_outputs,
        )
    }
    fn bound_decision(index: usize, field: &str, value_type: ExpressionType) -> BoundDecisionField {
        BoundDecisionField {
            executable_stage_index: index,
            stage_id: StageId::new("source").unwrap(),
            decision_field_id: DecisionFieldId::new("value").unwrap(),
            output_field_id: StageOutputFieldId::new(field).unwrap(),
            value_type,
        }
    }

    #[test]
    fn multiple_stages_execute_in_order_read_bound_output_and_aggregate_measurements() {
        let log = Arc::new(Mutex::new(vec![]));
        let plan = InspectionPlan::synthetic(
            vec![
                synthetic_stage(
                    "first",
                    "first",
                    SyntheticMode::Complete(true),
                    Arc::clone(&log),
                    None,
                ),
                synthetic_stage(
                    "second",
                    "second",
                    SyntheticMode::Complete(false),
                    Arc::clone(&log),
                    Some((0, "first")),
                ),
            ],
            ExecutableDecisionRule::AlwaysPass,
        );
        let (_, cancellation) = CancellationTrigger::new();
        let InspectionCoreOutcome::Completed(output) = inspect(&frame(), &plan, &cancellation)
        else {
            panic!()
        };
        assert_eq!(*log.lock().unwrap(), vec!["first", "second"]);
        assert_eq!(
            output
                .measurements
                .iter()
                .map(|m| m.stage_id.as_str())
                .collect::<Vec<_>>(),
            vec!["first", "second"]
        );
    }

    #[test]
    fn failed_stage_is_wrapped_and_short_circuits_later_stage_and_decision() {
        let log = Arc::new(Mutex::new(vec![]));
        let decision = ExecutableDecisionRule::Expression {
            original: crate::scheme::model::Expression::Literal(ExpressionValue::Bool(true)),
            executable: ExecutableExpression::StageOutputRef(bound_decision(
                9,
                "missing",
                ExpressionType::Bool,
            )),
        };
        let plan = InspectionPlan::synthetic(
            vec![
                synthetic_stage(
                    "first",
                    "first",
                    SyntheticMode::Complete(true),
                    Arc::clone(&log),
                    None,
                ),
                synthetic_stage(
                    "failed",
                    "failed",
                    SyntheticMode::Fail,
                    Arc::clone(&log),
                    None,
                ),
                synthetic_stage(
                    "later",
                    "later",
                    SyntheticMode::Complete(true),
                    Arc::clone(&log),
                    None,
                ),
            ],
            decision,
        );
        let (_, cancellation) = CancellationTrigger::new();
        assert_eq!(
            inspect(&frame(), &plan, &cancellation),
            InspectionCoreOutcome::Failed(InspectionError::OperatorExecutionFailed {
                stage_id: StageId::new("failed").unwrap(),
                operator_id: OperatorId::new("synthetic").unwrap(),
                code: "operator.synthetic.execution.failed".into(),
                diagnostic: "synthetic failure".into()
            })
        );
        assert_eq!(*log.lock().unwrap(), vec!["first", "failed"]);
    }

    #[test]
    fn cancelled_stage_short_circuits_later_stage_and_decision() {
        let log = Arc::new(Mutex::new(vec![]));
        let plan = InspectionPlan::synthetic(
            vec![
                synthetic_stage(
                    "first",
                    "first",
                    SyntheticMode::Complete(true),
                    Arc::clone(&log),
                    None,
                ),
                synthetic_stage(
                    "cancel",
                    "cancel",
                    SyntheticMode::Cancel,
                    Arc::clone(&log),
                    None,
                ),
                synthetic_stage(
                    "later",
                    "later",
                    SyntheticMode::Complete(true),
                    Arc::clone(&log),
                    None,
                ),
            ],
            ExecutableDecisionRule::AlwaysPass,
        );
        let (_, cancellation) = CancellationTrigger::new();
        assert_eq!(
            inspect(&frame(), &plan, &cancellation),
            InspectionCoreOutcome::Cancelled
        );
        assert_eq!(*log.lock().unwrap(), vec!["first", "cancel"]);
    }

    #[test]
    fn every_core_cancellation_boundary_short_circuits() {
        for target in [
            CoreBoundary::BeforeFirstStage,
            CoreBoundary::BetweenStages,
            CoreBoundary::BeforeDecision,
            CoreBoundary::BeforeCompleted,
        ] {
            let log = Arc::new(Mutex::new(vec![]));
            let stages = if target == CoreBoundary::BetweenStages {
                vec![
                    synthetic_stage(
                        "first",
                        "first",
                        SyntheticMode::Complete(true),
                        Arc::clone(&log),
                        None,
                    ),
                    synthetic_stage(
                        "second",
                        "second",
                        SyntheticMode::Complete(true),
                        Arc::clone(&log),
                        None,
                    ),
                ]
            } else {
                vec![synthetic_stage(
                    "first",
                    "first",
                    SyntheticMode::Complete(true),
                    Arc::clone(&log),
                    None,
                )]
            };
            let plan = InspectionPlan::synthetic(stages, ExecutableDecisionRule::AlwaysPass);
            let (trigger, cancellation) = CancellationTrigger::new();
            let outcome = inspect_with_boundary_hook(&frame(), &plan, &cancellation, |boundary| {
                if boundary == target {
                    trigger.cancel()
                }
            });
            assert_eq!(outcome, InspectionCoreOutcome::Cancelled, "{target:?}");
        }
    }

    #[test]
    fn boolean_short_circuit_and_compare_order_are_observable() {
        for expression in [
            ExecutableExpression::And(vec![
                ExecutableExpression::Literal(ExpressionValue::Bool(false)),
                ExecutableExpression::Literal(ExpressionValue::Bool(true)),
            ]),
            ExecutableExpression::Or(vec![
                ExecutableExpression::Literal(ExpressionValue::Bool(true)),
                ExecutableExpression::Literal(ExpressionValue::Bool(false)),
            ]),
        ] {
            let mut literals = 0;
            evaluate_with_hook(&expression, &[], &mut |node| {
                if matches!(node, ExecutableExpression::Literal(_)) {
                    literals += 1;
                    assert_eq!(literals, 1, "short-circuited RHS evaluated");
                }
            });
            assert_eq!(literals, 1);
        }
        let expression = ExecutableExpression::Compare {
            operator: ComparisonOperator::Eq,
            left: Box::new(ExecutableExpression::Literal(ExpressionValue::Int64(1))),
            right: Box::new(ExecutableExpression::Literal(ExpressionValue::Int64(2))),
        };
        let mut order = vec![];
        evaluate_with_hook(&expression, &[], &mut |node| {
            if let ExecutableExpression::Literal(ExpressionValue::Int64(value)) = node {
                order.push(*value)
            }
        });
        assert_eq!(order, vec![1, 2]);
    }

    #[test]
    fn missing_output_missing_field_and_type_mismatch_are_contract_panics() {
        let output = Arc::new(bool_output(true));
        for (binding, outputs) in [
            (
                bound_decision(1, "value", ExpressionType::Bool),
                vec![Arc::clone(&output)],
            ),
            (
                bound_decision(0, "missing", ExpressionType::Bool),
                vec![Arc::clone(&output)],
            ),
            (
                bound_decision(0, "value", ExpressionType::Int64),
                vec![Arc::clone(&output)],
            ),
        ] {
            assert!(std::panic::catch_unwind(|| decision_field(&binding, &outputs)).is_err());
        }
    }

    #[test]
    fn identical_input_and_boundary_sequence_are_deterministic() {
        fn run() -> (InspectionCoreOutcome, Vec<&'static str>) {
            let log = Arc::new(Mutex::new(vec![]));
            let plan = InspectionPlan::synthetic(
                vec![
                    synthetic_stage(
                        "first",
                        "first",
                        SyntheticMode::Complete(true),
                        Arc::clone(&log),
                        None,
                    ),
                    synthetic_stage(
                        "second",
                        "second",
                        SyntheticMode::Complete(false),
                        Arc::clone(&log),
                        Some((0, "first")),
                    ),
                ],
                ExecutableDecisionRule::AlwaysFail,
            );
            let (_, cancellation) = CancellationTrigger::new();
            let outcome = inspect_with_boundary_hook(&frame(), &plan, &cancellation, |_| {});
            let observed = log.lock().unwrap().clone();
            (outcome, observed)
        }
        assert_eq!(run(), run());
    }
}
