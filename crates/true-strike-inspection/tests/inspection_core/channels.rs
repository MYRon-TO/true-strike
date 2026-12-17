use super::*;
use true_strike_inspection::plan::InspectionPlanBuilder;
use true_strike_inspection::runtime::result::StageOutputValue;

fn marked_part() -> InspectionSchemeConfig {
    decode(include_bytes!(
        "../../../../tests/fixtures/config/marked_part_v3.json"
    ))
    .unwrap()
}

fn channel(id: &str) -> ChannelId {
    ChannelId::new(id).unwrap()
}

fn image(matched: bool) -> Arc<Frame> {
    Arc::new(frame(if matched { [64, 128, 64] } else { [255, 0, 0] }))
}

fn run(
    config: &InspectionSchemeConfig,
    registry: &OperatorRegistry,
    left: bool,
    right: bool,
) -> InspectionCoreOutcome {
    let frames = FrameSet::new([
        (channel("left"), image(left)),
        (channel("right"), image(right)),
    ])
    .unwrap();
    let plan = build_inspection_plan(config, registry).unwrap();
    let (_, observer) = CancellationTrigger::new();
    inspect(
        &frames,
        &InspectionTaskPlan::Workpiece(Arc::new(plan)),
        &observer,
    )
}

#[test]
fn workpiece_or_binds_both_local_zero_indices_by_global_stage_identity() {
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let mut config = marked_part();
    for _ in 0..2 {
        for (left, right) in [(true, false), (false, true), (false, false)] {
            let InspectionCoreOutcome::Completed(output) = run(&config, &registry, left, right)
            else {
                panic!("expected workpiece output")
            };
            let decision = if left || right {
                InspectionDecision::Pass
            } else {
                InspectionDecision::Fail
            };
            assert_eq!(output.scope_result, ScopeResult::Workpiece(decision));
            assert_eq!(output.channels.len(), 2);
            for (actual, expected) in output.channels.iter().zip(&config.channels) {
                assert_eq!(actual.channel_id, expected.channel_id);
                let [stage] = actual.stage_outputs.as_slice() else {
                    panic!("expected one stage per channel")
                };
                assert_eq!(stage.stage_id, expected.stages[0].stage_id);
                let matched = if actual.channel_id == channel("left") {
                    left
                } else {
                    right
                };
                assert_eq!(
                    stage
                        .output
                        .fields
                        .iter()
                        .find(|field| field.field_id.as_str() == "matched")
                        .unwrap()
                        .value,
                    StageOutputValue::Bool(matched)
                );
            }
        }
        config.channels.reverse();
    }
}

#[test]
fn right_failure_discards_left_success_despite_true_or_operand() {
    let mut config = marked_part();
    config.channels[1].stages[0].operator_id = OperatorId::new("synthetic_failure").unwrap();
    assert!(matches!(run(&config, &failure_registry(), true, false),
        InspectionCoreOutcome::Failed(InspectionError::OperatorExecutionFailed { channel_id, stage_id, operator_id, .. })
        if channel_id == channel("right") && stage_id.as_str() == "right_mark" && operator_id.as_str() == "synthetic_failure"));
}

#[test]
fn channel_test_ignores_unfinished_workpiece_and_never_decides() {
    let builder = InspectionPlanBuilder::new(Arc::new(OperatorRegistry::formal(
        cancellation_grace_period_fixture(),
    )));
    let mut config = marked_part();
    config.channels[0].stages.clear();
    assert!(builder.build(&config).is_err());
    let id = channel("right");
    let plan = InspectionTaskPlan::Channel(Arc::new(builder.build_channel(&config, &id).unwrap()));
    config.channels.clear();
    assert_eq!(plan.scheme_id(), &config.scheme_id);
    assert_eq!(plan.revision(), config.revision);
    assert_eq!(plan.channels()[0].display_name(), "右端");
    let frames = FrameSet::new([(id.clone(), image(false))]).unwrap();
    let (_, observer) = CancellationTrigger::new();
    let InspectionCoreOutcome::Completed(output) = inspect(&frames, &plan, &observer) else {
        panic!("expected local output")
    };
    assert_eq!(output.scope_result, ScopeResult::ChannelTest);
    assert_eq!(output.channels.len(), 1);
    assert_eq!(output.channels[0].channel_id, id);
    assert_eq!(
        output.channels[0].stage_outputs[0].stage_id.as_str(),
        "right_mark"
    );
}

#[test]
fn disabled_channels_remain_in_plan_order_and_execute_explicit_rule() {
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let mut config = marked_part();
    config.channels.reverse();
    for channel in &mut config.channels {
        channel.stages[0].enabled = false;
    }
    config.decision_rule = DecisionRule::AlwaysFail;
    let InspectionCoreOutcome::Completed(output) = run(&config, &registry, true, true) else {
        panic!("expected empty workpiece output")
    };
    assert_eq!(
        output.scope_result,
        ScopeResult::Workpiece(InspectionDecision::Fail)
    );
    assert_eq!(
        output
            .channels
            .iter()
            .map(|result| result.channel_id.as_str())
            .collect::<Vec<_>>(),
        ["right", "left"]
    );
    assert!(
        output
            .channels
            .iter()
            .all(|result| result.stage_outputs.is_empty())
    );
}
