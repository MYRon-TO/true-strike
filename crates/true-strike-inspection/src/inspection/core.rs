//! Pure synchronous orchestration of one immutable inspection plan.

use std::sync::Arc;

use crate::domain::frame::{Frame, FrameSet};
use crate::execution_contracts::{
    BoundPriorOutput, CancellationObserver, ExpressionType, FrameAccess, OperatorExecutionContext,
    OperatorOutcome, assert_output_contract, assert_visualization_contract,
};
use crate::inspection::artifact::TaskArtifactProvider;
use crate::inspection::result::{
    ChannelOutput, InspectionCoreOutcome, InspectionCoreOutput, InspectionDecision,
    InspectionError, OrderedStageOutput, ScopeResult, StageOutput, StageOutputValue, Visualization,
};
use crate::inspection_plan::{
    BoundDecisionField, ChannelPlan, ExecutableComparisonOperator, ExecutableDecisionRule,
    ExecutableExpression, ExecutableExpressionValue, InspectionTaskPlan,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CoreBoundary {
    BeforeChannel,
    BetweenStages,
    BeforeDecision,
    BeforeCompleted,
}

/// Executes the fixed channels in plan order, independent of frame-set key order.
pub fn inspect(
    frames: &FrameSet,
    plan: &InspectionTaskPlan,
    cancellation: &CancellationObserver,
) -> InspectionCoreOutcome {
    inspect_with_boundary_hook(frames, plan, cancellation, |_| {})
}

fn inspect_with_boundary_hook(
    frames: &FrameSet,
    plan: &InspectionTaskPlan,
    cancellation: &CancellationObserver,
    mut boundary_hook: impl FnMut(CoreBoundary),
) -> InspectionCoreOutcome {
    assert_eq!(
        frames.channel_ids().len(),
        plan.channels().len(),
        "frame set does not match plan"
    );
    let mut channels = Vec::with_capacity(plan.channels().len());
    for channel in plan.channels() {
        boundary_hook(CoreBoundary::BeforeChannel);
        if cancellation.is_cancelled() {
            return InspectionCoreOutcome::Cancelled;
        }
        let frame = frames
            .get(channel.channel_id())
            .expect("missing fixed channel frame");
        match inspect_channel(frame, channel, cancellation, &mut boundary_hook) {
            Ok(output) => channels.push(output),
            Err(ChannelStop::Failed(error)) => return InspectionCoreOutcome::Failed(error),
            Err(ChannelStop::Cancelled) => return InspectionCoreOutcome::Cancelled,
        }
    }
    let scope_result = match plan {
        InspectionTaskPlan::Channel(_) => ScopeResult::ChannelTest,
        InspectionTaskPlan::Workpiece(plan) => {
            boundary_hook(CoreBoundary::BeforeDecision);
            if cancellation.is_cancelled() {
                return InspectionCoreOutcome::Cancelled;
            }
            let decision = match plan.decision_rule() {
                ExecutableDecisionRule::AlwaysPass => InspectionDecision::Pass,
                ExecutableDecisionRule::AlwaysFail => InspectionDecision::Fail,
                ExecutableDecisionRule::Expression { executable, .. } => {
                    match evaluate(executable, &channels) {
                        RuntimeValue::Bool(true) => InspectionDecision::Pass,
                        RuntimeValue::Bool(false) => InspectionDecision::Fail,
                        _ => panic!("validated decision expression root is not Bool"),
                    }
                }
            };
            ScopeResult::Workpiece(decision)
        }
    };
    boundary_hook(CoreBoundary::BeforeCompleted);
    if cancellation.is_cancelled() {
        return InspectionCoreOutcome::Cancelled;
    }
    InspectionCoreOutcome::Completed(InspectionCoreOutput {
        scope_result,
        channels,
    })
}

enum ChannelStop {
    Failed(InspectionError),
    Cancelled,
}

fn inspect_channel(
    frame: &Frame,
    plan: &ChannelPlan,
    cancellation: &CancellationObserver,
    boundary_hook: &mut impl FnMut(CoreBoundary),
) -> Result<ChannelOutput, ChannelStop> {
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
    let mut stage_outputs = Vec::with_capacity(plan.executable_stages().len());
    let mut visualization_primitives = Vec::new();

    for (stage_index, stage) in plan.executable_stages().iter().enumerate() {
        if stage_index > 0 {
            boundary_hook(CoreBoundary::BetweenStages);
        }
        if cancellation.is_cancelled() {
            return Err(ChannelStop::Cancelled);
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
                assert_visualization_contract(
                    &visualization,
                    stage.stage_id(),
                    stage.output_contract(),
                    frame,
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
                stage_outputs.push(OrderedStageOutput {
                    stage_id: stage.stage_id().clone(),
                    output: output.clone(),
                });
                if let Visualization::Primitives(primitives) = visualization {
                    visualization_primitives.extend(primitives);
                }
                outputs.push(Arc::new(output));
                measurements.extend(stage_measurements);
                defects.extend(stage_defects);
            }
            OperatorOutcome::Failed(error) => {
                return Err(ChannelStop::Failed(
                    InspectionError::OperatorExecutionFailed {
                        channel_id: plan.channel_id().clone(),
                        stage_id: stage.stage_id().clone(),
                        operator_id: stage.operator_id().clone(),
                        code: error.code,
                        diagnostic: error.diagnostic,
                    },
                ));
            }
            OperatorOutcome::Cancelled => return Err(ChannelStop::Cancelled),
        }
    }

    Ok(ChannelOutput {
        channel_id: plan.channel_id().clone(),
        stage_outputs,
        measurements,
        defects,
        visualization: if visualization_primitives.is_empty() {
            Visualization::None
        } else {
            Visualization::Primitives(visualization_primitives)
        },
    })
}

#[derive(Clone, Debug, PartialEq)]
enum RuntimeValue {
    Bool(bool),
    Int64(i64),
    Float64(f64),
    String(String),
}

fn evaluate(expression: &ExecutableExpression, outputs: &[ChannelOutput]) -> RuntimeValue {
    evaluate_with_hook(expression, outputs, &mut |_| {})
}

fn evaluate_with_hook(
    expression: &ExecutableExpression,
    outputs: &[ChannelOutput],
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

fn literal(value: &ExecutableExpressionValue) -> RuntimeValue {
    match value {
        ExecutableExpressionValue::Bool(value) => RuntimeValue::Bool(*value),
        ExecutableExpressionValue::Int64(value) => RuntimeValue::Int64(*value),
        ExecutableExpressionValue::Float64(value) => RuntimeValue::Float64(value.get()),
        ExecutableExpressionValue::String(value) => RuntimeValue::String(value.clone()),
    }
}

fn decision_field(binding: &BoundDecisionField, outputs: &[ChannelOutput]) -> RuntimeValue {
    let channel = outputs
        .get(binding.channel_index)
        .expect("bound decision channel is missing at runtime");
    assert_eq!(
        channel.channel_id, binding.channel_id,
        "bound decision channel changed"
    );
    let output = channel
        .stage_outputs
        .get(binding.executable_stage_index)
        .expect("bound decision output is missing at runtime");
    assert_eq!(
        output.stage_id, binding.stage_id,
        "bound decision stage changed"
    );
    let field = output
        .output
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

fn compare(
    operator: ExecutableComparisonOperator,
    left: &RuntimeValue,
    right: &RuntimeValue,
) -> bool {
    use ExecutableComparisonOperator::{Eq, Ge, Gt, Le, Lt, Ne};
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
#[path = "core_tests/mod.rs"]
mod tests;
