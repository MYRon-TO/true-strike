use super::*;

#[test]
fn multiple_stages_execute_in_order_read_bound_output_and_aggregate_measurements() {
    let log = Arc::new(Mutex::new(vec![]));
    let plan = InspectionTaskPlan::synthetic(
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
    let InspectionCoreOutcome::Completed(output) = inspect(&frame(), &plan, &cancellation) else {
        panic!()
    };
    assert_eq!(*log.lock().unwrap(), vec!["first", "second"]);
    assert_eq!(
        output.channels[0]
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
        original: crate::config::model::Expression::Literal(ExpressionValue::Bool(true)),
        executable: ExecutableExpression::StageOutputRef(bound_decision(
            9,
            "missing",
            ExpressionType::Bool,
        )),
    };
    let plan = InspectionTaskPlan::synthetic(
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
            channel_id: ChannelId::new("main").unwrap(),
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
    let plan = InspectionTaskPlan::synthetic(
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
        CoreBoundary::BeforeChannel,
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
        let plan = InspectionTaskPlan::synthetic(stages, ExecutableDecisionRule::AlwaysPass);
        let (trigger, cancellation) = CancellationTrigger::new();
        let outcome = inspect_with_boundary_hook(&frame(), &plan, &cancellation, |boundary| {
            if boundary == target {
                trigger.cancel()
            }
        });
        assert_eq!(
            outcome,
            InspectionCoreOutcome::Cancelled,
            "{target:?}: cancellation returns no InspectionCoreOutput or partial visualization/stage_outputs"
        );
    }
}

#[test]
fn boolean_short_circuit_and_compare_order_are_observable() {
    for expression in [
        ExecutableExpression::And(vec![
            ExecutableExpression::Literal(ExecutableExpressionValue::Bool(false)),
            ExecutableExpression::Literal(ExecutableExpressionValue::Bool(true)),
        ]),
        ExecutableExpression::Or(vec![
            ExecutableExpression::Literal(ExecutableExpressionValue::Bool(true)),
            ExecutableExpression::Literal(ExecutableExpressionValue::Bool(false)),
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
        operator: ExecutableComparisonOperator::Eq,
        left: Box::new(ExecutableExpression::Literal(
            ExecutableExpressionValue::Int64(1),
        )),
        right: Box::new(ExecutableExpression::Literal(
            ExecutableExpressionValue::Int64(2),
        )),
    };
    let mut order = vec![];
    evaluate_with_hook(&expression, &[], &mut |node| {
        if let ExecutableExpression::Literal(ExecutableExpressionValue::Int64(value)) = node {
            order.push(*value)
        }
    });
    assert_eq!(order, vec![1, 2]);
}

#[test]
fn missing_output_missing_field_and_type_mismatch_are_contract_panics() {
    let outputs = [ChannelOutput {
        channel_id: ChannelId::new("main").unwrap(),
        stage_outputs: vec![OrderedStageOutput {
            stage_id: StageId::new("source").unwrap(),
            output: bool_output(true),
        }],
        measurements: vec![],
        defects: vec![],
        visualization: Visualization::None,
    }];
    for binding in [
        bound_decision(1, "value", ExpressionType::Bool),
        bound_decision(0, "missing", ExpressionType::Bool),
        bound_decision(0, "value", ExpressionType::Int64),
    ] {
        assert!(std::panic::catch_unwind(|| decision_field(&binding, &outputs)).is_err());
    }
}
