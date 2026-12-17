use super::*;
use std::sync::Mutex;

use true_strike_inspection::runtime::operator::OperatorExecutionContext;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProbeAction {
    Run,
    Fail,
    Cancel,
}

static PROBE: Mutex<(ProbeAction, ProbeAction, Vec<&'static str>)> =
    Mutex::new((ProbeAction::Run, ProbeAction::Run, Vec::new()));
static TEST_LOCK: Mutex<()> = Mutex::new(());

struct ProbeExecutable {
    name: &'static str,
    inner: Arc<dyn ExecutableOperator>,
}

impl ExecutableOperator for ProbeExecutable {
    fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome {
        let action = {
            let mut probe = PROBE.lock().unwrap();
            probe.2.push(self.name);
            if self.name == "color" {
                probe.0
            } else {
                probe.1
            }
        };
        match action {
            ProbeAction::Run => self.inner.execute(context),
            ProbeAction::Fail => OperatorOutcome::Failed(OperatorExecutionError {
                code: format!("operator.{}.execution.probe_failure", self.name),
                diagnostic: "deterministic execution probe failure".into(),
            }),
            ProbeAction::Cancel => OperatorOutcome::Cancelled,
        }
    }
}

fn color_probe(parameters: &ParameterValue) -> Arc<dyn ExecutableOperator> {
    let descriptor = color_mean_match::descriptor();
    Arc::new(ProbeExecutable {
        name: "color",
        inner: (descriptor.build_contract.builder)(parameters),
    })
}

fn shape_probe(parameters: &ParameterValue) -> Arc<dyn ExecutableOperator> {
    let descriptor = true_strike_inspection::operators::shape_template_match::descriptor();
    Arc::new(ProbeExecutable {
        name: "shape",
        inner: (descriptor.build_contract.builder)(parameters),
    })
}

fn probe_registry() -> OperatorRegistry {
    let mut color = color_mean_match::descriptor();
    color.build_contract.builder = color_probe;
    let mut shape = true_strike_inspection::operators::shape_template_match::descriptor();
    shape.build_contract.builder = shape_probe;
    OperatorRegistry::new(vec![color, shape], Duration::from_secs(10))
}

fn color_stage(id: &str) -> StageConfig {
    let mut stage = documented_config().channels[0].stages.remove(0);
    stage.stage_id = StageId::new(id).unwrap();
    stage
}

fn mixed_config(shape_first: bool) -> InspectionSchemeConfig {
    let mut config = shape_config(DecisionRule::AlwaysPass);
    config.scheme_id = SchemeId::new("mixed_shape_color").unwrap();
    let color = color_stage("color");
    if shape_first {
        config.channels[0].stages.push(color);
    } else {
        config.channels[0].stages.insert(0, color);
    }
    config.decision_rule = DecisionRule::Expression(Expression::And(vec![
        Expression::StageOutputRef {
            stage_id: StageId::new("color").unwrap(),
            field_id: DecisionFieldId::new("matched").unwrap(),
        },
        shape_ref("matched"),
    ]));
    config
}

fn set_probe(color: ProbeAction, shape: ProbeAction) {
    *PROBE.lock().unwrap() = (color, shape, Vec::new());
}

fn probe_log() -> Vec<&'static str> {
    PROBE.lock().unwrap().2.clone()
}

fn execute(config: &InspectionSchemeConfig, registry: &OperatorRegistry) -> InspectionCoreOutcome {
    let plan = build_inspection_plan(config, registry).unwrap();
    let (_, cancellation) = CancellationTrigger::new();
    inspect_main(&shape_frame(1280, 720, false), &plan, &cancellation)
}

#[test]
fn mixed_operators_preserve_order_measurements_decision_and_short_circuiting() {
    let _guard = TEST_LOCK.lock().unwrap();
    let registry = probe_registry();

    for (shape_first, expected_order, expected_fields) in [
        (
            false,
            vec!["color", "shape"],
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
                "pixel_count",
                "score",
                "translation_x",
                "translation_y",
                "rotation_deg",
                "edge_coverage",
                "missing_ratio",
            ],
        ),
        (
            true,
            vec!["shape", "color"],
            vec![
                "score",
                "translation_x",
                "translation_y",
                "rotation_deg",
                "edge_coverage",
                "missing_ratio",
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
            ],
        ),
    ] {
        set_probe(ProbeAction::Run, ProbeAction::Run);
        let InspectionCoreOutcome::Completed(output) =
            execute(&mixed_config(shape_first), &registry)
        else {
            panic!("mixed plan must complete")
        };
        assert_eq!(probe_log(), expected_order);
        assert_eq!(
            output.scope_result,
            ScopeResult::Workpiece(InspectionDecision::Fail)
        );
        let output = &output.channels[0];
        assert_eq!(
            output
                .measurements
                .iter()
                .map(|m| m.field_id.as_str())
                .collect::<Vec<_>>(),
            expected_fields
        );
        assert_eq!(
            output
                .stage_outputs
                .iter()
                .map(|value| value.stage_id.as_str())
                .collect::<Vec<_>>(),
            expected_order,
        );
        let true_strike_inspection::runtime::result::Visualization::Primitives(primitives) =
            &output.visualization
        else {
            panic!("shape must contribute visualization")
        };
        assert_eq!(primitives.len(), 4, "color contributes no primitives");
        assert!(
            primitives
                .iter()
                .all(|primitive| primitive.source_stage_id.as_str() == "shape")
        );
        assert_eq!(
            primitives
                .iter()
                .map(|primitive| primitive.semantic)
                .collect::<Vec<_>>(),
            [
                true_strike_inspection::runtime::result::VisualizationSemantic::SearchRegion,
                true_strike_inspection::runtime::result::VisualizationSemantic::ExpectedTemplate,
                true_strike_inspection::runtime::result::VisualizationSemantic::BestMatch,
                true_strike_inspection::runtime::result::VisualizationSemantic::MissingTemplate,
            ]
        );
    }

    for (shape_first, color, shape, expected) in [
        (true, ProbeAction::Run, ProbeAction::Fail, vec!["shape"]),
        (true, ProbeAction::Run, ProbeAction::Cancel, vec!["shape"]),
        (false, ProbeAction::Fail, ProbeAction::Run, vec!["color"]),
        (false, ProbeAction::Cancel, ProbeAction::Run, vec!["color"]),
    ] {
        set_probe(color, shape);
        let outcome = execute(&mixed_config(shape_first), &registry);
        assert_eq!(probe_log(), expected);
        assert!(matches!(
            outcome,
            InspectionCoreOutcome::Failed(_) | InspectionCoreOutcome::Cancelled
        ));
    }
}

#[test]
fn two_shape_stages_contribute_eight_primitives_and_outputs_in_plan_order() {
    let mut config = shape_config(DecisionRule::AlwaysPass);
    let mut second = config.channels[0].stages[0].clone();
    second.stage_id = StageId::new("shape_second").unwrap();
    config.channels[0].stages.push(second);
    let InspectionCoreOutcome::Completed(output) = execute(
        &config,
        &OperatorRegistry::formal(cancellation_grace_period_fixture()),
    ) else {
        panic!("two-shape plan must complete")
    };
    let output = &output.channels[0];
    assert_eq!(
        output
            .stage_outputs
            .iter()
            .map(|value| value.stage_id.as_str())
            .collect::<Vec<_>>(),
        ["shape", "shape_second"]
    );
    let true_strike_inspection::runtime::result::Visualization::Primitives(primitives) =
        &output.visualization
    else {
        panic!("two-shape visualization expected")
    };
    assert_eq!(primitives.len(), 8);
    assert!(
        primitives[..4]
            .iter()
            .all(|primitive| primitive.source_stage_id.as_str() == "shape")
    );
    assert!(
        primitives[4..]
            .iter()
            .all(|primitive| primitive.source_stage_id.as_str() == "shape_second")
    );
    let semantics = [
        true_strike_inspection::runtime::result::VisualizationSemantic::SearchRegion,
        true_strike_inspection::runtime::result::VisualizationSemantic::ExpectedTemplate,
        true_strike_inspection::runtime::result::VisualizationSemantic::BestMatch,
        true_strike_inspection::runtime::result::VisualizationSemantic::MissingTemplate,
    ];
    assert_eq!(
        primitives[..4]
            .iter()
            .map(|value| value.semantic)
            .collect::<Vec<_>>(),
        semantics
    );
    assert_eq!(
        primitives[4..]
            .iter()
            .map(|value| value.semantic)
            .collect::<Vec<_>>(),
        semantics
    );
}

#[test]
fn disabled_shape_is_neither_executed_nor_referenceable() {
    let _guard = TEST_LOCK.lock().unwrap();
    let registry = probe_registry();
    let mut config = mixed_config(false);
    config.channels[0].stages[1].enabled = false;
    config.decision_rule = DecisionRule::AlwaysPass;
    set_probe(ProbeAction::Run, ProbeAction::Fail);
    let InspectionCoreOutcome::Completed(output) = execute(&config, &registry) else {
        panic!("disabled shape must not affect execution")
    };
    assert_eq!(probe_log(), ["color"]);
    let output = &output.channels[0];
    assert_eq!(output.measurements.len(), 10);
    assert_eq!(
        output.visualization,
        true_strike_inspection::runtime::result::Visualization::None
    );
    assert_eq!(output.stage_outputs.len(), 1);
    assert_eq!(output.stage_outputs[0].stage_id.as_str(), "color");

    config.decision_rule = DecisionRule::Expression(shape_ref("matched"));
    assert!(build_inspection_plan(&config, &registry).is_err());
}

#[test]
fn shape_template_round_trip_builds_identical_test_and_production_plans() {
    let _guard = TEST_LOCK.lock().unwrap();
    let registry = OperatorRegistry::formal(cancellation_grace_period_fixture());
    let config = mixed_config(true);
    let encoded = true_strike_inspection::config::encode(&config, &registry).unwrap();
    let reloaded = true_strike_inspection::config::decode(&encoded).unwrap();
    assert_eq!(reloaded, config);

    let test_plan = build_inspection_plan(&config, &registry).unwrap();
    let production_plan = build_inspection_plan(&reloaded, &registry).unwrap();
    let image = shape_frame(1280, 720, false);
    let (_, cancellation) = CancellationTrigger::new();
    assert_eq!(
        inspect_main(&image, &test_plan, &cancellation),
        inspect_main(&image, &production_plan, &cancellation)
    );
}
