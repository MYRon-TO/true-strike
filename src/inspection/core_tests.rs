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
        stage_outputs: vec![],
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
    Measurement, MeasurementUnit, MeasurementValue, PixelPoint, PixelPointSet, PixelRect,
    StageOutputField, VisualizationGeometry, VisualizationPrimitive, VisualizationSemantic,
};
use crate::scheme::plan::{BoundPriorOutput as PlanPriorOutput, ExecutableStage};
use crate::scheme::registry::{
    OutputContract, StageOutputFieldDescriptor, StageOutputType, VisualizationDescriptor,
};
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
        name.to_owned(),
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
    let InspectionCoreOutcome::Completed(output) = inspect(&frame(), &plan, &cancellation) else {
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

struct VisualizationViolationOperator {
    visualization: Visualization,
}

impl ExecutableOperator for VisualizationViolationOperator {
    fn execute(&self, _: OperatorExecutionContext<'_>) -> OperatorOutcome {
        OperatorOutcome::Completed {
            output: bool_output(true),
            measurements: vec![],
            defects: vec![],
            visualization: self.visualization.clone(),
        }
    }
}

#[test]
fn visualization_contract_violations_panic_through_core_execution() {
    use crate::inspection::result::{VisualizationCoordinateSystem, VisualizationGeometryKind};
    use crate::scheme::FiniteF64;

    let large = Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(2, 2, vec![0; 12]).unwrap(),
    );
    let finite = |value| FiniteF64::new(value).unwrap();
    let stage_id = StageId::new("visual").unwrap();
    let point = PixelPoint::new(finite(0.0), finite(0.0), &large).unwrap();
    let outside = PixelPoint::new(finite(1.0), finite(1.0), &large).unwrap();
    let primitive = |source: StageId, semantic, geometry| VisualizationPrimitive {
        source_stage_id: source,
        semantic,
        geometry,
    };
    let point_geometry =
        || VisualizationGeometry::PixelPointSet(PixelPointSet::new(vec![point]).unwrap());
    let descriptor = |semantic, geometry_kind, max_elements| VisualizationDescriptor {
        semantic,
        geometry_kind,
        coordinate_system: VisualizationCoordinateSystem::FramePixelTopLeftV1,
        max_elements,
    };
    let declared = descriptor(
        VisualizationSemantic::BestMatch,
        VisualizationGeometryKind::PixelPointSet,
        1,
    );
    let cases = vec![
        ("omitted", Visualization::None, vec![declared.clone()]),
        (
            "undeclared",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::BestMatch,
                point_geometry(),
            )]),
            vec![],
        ),
        (
            "wrong-stage",
            Visualization::Primitives(vec![primitive(
                StageId::new("other").unwrap(),
                VisualizationSemantic::BestMatch,
                point_geometry(),
            )]),
            vec![declared.clone()],
        ),
        (
            "wrong-semantic",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::ExpectedTemplate,
                point_geometry(),
            )]),
            vec![declared.clone()],
        ),
        (
            "wrong-geometry",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::BestMatch,
                VisualizationGeometry::PixelRect(
                    PixelRect::new(finite(0.0), finite(0.0), finite(1.0), finite(1.0), &large)
                        .unwrap(),
                ),
            )]),
            vec![declared.clone()],
        ),
        (
            "over-capacity",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::BestMatch,
                point_geometry(),
            )]),
            vec![descriptor(
                VisualizationSemantic::BestMatch,
                VisualizationGeometryKind::PixelPointSet,
                0,
            )],
        ),
        (
            "out-of-frame",
            Visualization::Primitives(vec![primitive(
                stage_id.clone(),
                VisualizationSemantic::BestMatch,
                VisualizationGeometry::PixelPointSet(PixelPointSet::new(vec![outside]).unwrap()),
            )]),
            vec![declared],
        ),
    ];
    for (name, visualization, descriptors) in cases {
        let mut contract = output_contract();
        contract.visualization = descriptors;
        let stage = ExecutableStage::synthetic(
            stage_id.clone(),
            name.into(),
            OperatorId::new("synthetic").unwrap(),
            contract,
            Arc::new(VisualizationViolationOperator { visualization }),
            vec![],
        );
        let plan = InspectionPlan::synthetic(vec![stage], ExecutableDecisionRule::AlwaysPass);
        let (_, cancellation) = CancellationTrigger::new();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inspect(
                &frame(),
                &plan,
                &cancellation
            )))
            .is_err(),
            "{name} must panic through Core"
        );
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
