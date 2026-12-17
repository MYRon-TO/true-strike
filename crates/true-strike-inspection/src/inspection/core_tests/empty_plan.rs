use super::*;

#[test]
fn empty_plan_executes_its_explicit_rule_deterministically() {
    let (_, cancellation) = CancellationTrigger::new();
    let pass_plan = empty_plan(DecisionRule::AlwaysPass);
    let fail_plan = empty_plan(DecisionRule::AlwaysFail);
    let expected_pass = InspectionCoreOutcome::Completed(InspectionCoreOutput {
        scope_result: ScopeResult::Workpiece(InspectionDecision::Pass),
        channels: vec![ChannelOutput {
            channel_id: ChannelId::new("main").unwrap(),
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        }],
    });
    assert_eq!(inspect(&frame(), &pass_plan, &cancellation), expected_pass);
    assert_eq!(inspect(&frame(), &pass_plan, &cancellation), expected_pass);
    assert!(matches!(
        inspect(&frame(), &fail_plan, &cancellation),
        InspectionCoreOutcome::Completed(InspectionCoreOutput {
            scope_result: ScopeResult::Workpiece(InspectionDecision::Fail),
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
    let expression = crate::config::model::Expression::And(vec![
        crate::config::model::Expression::Compare {
            operator: ComparisonOperator::Eq,
            left: Box::new(crate::config::model::Expression::Literal(
                ExpressionValue::Float64(crate::config::model::FiniteF64::new(-0.0).unwrap()),
            )),
            right: Box::new(crate::config::model::Expression::Literal(
                ExpressionValue::Float64(crate::config::model::FiniteF64::new(0.0).unwrap()),
            )),
        },
        crate::config::model::Expression::Literal(ExpressionValue::Bool(true)),
    ]);
    let (_, cancellation) = CancellationTrigger::new();
    assert!(matches!(
        inspect(
            &frame(),
            &empty_plan(DecisionRule::Expression(expression)),
            &cancellation
        ),
        InspectionCoreOutcome::Completed(InspectionCoreOutput {
            scope_result: ScopeResult::Workpiece(InspectionDecision::Pass),
            ..
        })
    ));
}
