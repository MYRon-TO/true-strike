use super::*;

use crate::builtin_operators::registry::{
    BuildContract, DerivedArtifactRequirement, InputContract, OperatorDescriptor,
    ParameterContract, ParameterField, ParameterSchema, PriorOutputInputDescriptor,
};
use crate::domain::frame::Frame;
use crate::execution_contracts::{
    ArtifactKind, ArtifactParameter, ArtifactType, CancellationObserver, DerivedArtifactDescriptor,
    DerivedArtifactOutcome, ExecutableOperator, OperatorExecutionContext, OperatorOutcome,
};
use crate::scheme_config::error::{ParameterPath, ParameterPathSegment};
use crate::scheme_config::{FiniteF64, StageConfig};

#[test]
fn artifact_parameter_binding_preserves_float_bits() {
    let negative_zero = FiniteF64::new(-0.0).unwrap();
    assert_eq!(
        artifact_parameter_from_value(&ParameterValue::Float64(negative_zero)),
        ArtifactParameter::Float64((-0.0f64).to_bits())
    );
}

const ARTIFACT_FAILURE: &str = "operator.synthetic_consumer.execution.artifact_failed";
struct SyntheticExecutable(crate::execution_contracts::ArtifactKey<i64>);

impl ExecutableOperator for SyntheticExecutable {
    fn execute(&self, context: OperatorExecutionContext<'_>) -> OperatorOutcome {
        let DerivedArtifactOutcome::Completed(red) =
            context.artifacts.request(&self.0, ARTIFACT_FAILURE)
        else {
            panic!("expected a derived red value")
        };
        let mut output = (*context.prior_outputs[0].output).clone();
        assert_eq!(
            output.fields[0].value,
            crate::execution_contracts::StageOutputValue::Bool(*red == 0)
        );
        output.fields[0].value = crate::execution_contracts::StageOutputValue::Bool(*red > 0);
        OperatorOutcome::Completed {
            output,
            measurements: vec![],
            defects: vec![],
            visualization: crate::execution_contracts::Visualization::None,
        }
    }
}

fn synthetic_builder(parameters: &ParameterValue) -> Arc<dyn ExecutableOperator> {
    let scale = value_at_path(parameters, &field_path("scale")).unwrap();
    Arc::new(SyntheticExecutable(
        crate::execution_contracts::ArtifactKey::new(
            ArtifactKind::new("scaled_value"),
            ArtifactType::Int64,
            vec![artifact_parameter_from_value(scale)],
        ),
    ))
}

fn panicking_builder(_: &ParameterValue) -> Arc<dyn ExecutableOperator> {
    panic!("synthetic builder failure")
}

fn field_path(name: &str) -> ParameterPath {
    ParameterPath::root().with(ParameterPathSegment::Field(
        crate::domain::id::ParameterFieldId::new(name).unwrap(),
    ))
}

fn synthetic_descriptor(operator_id: &str, panic_during_build: bool) -> OperatorDescriptor {
    let mut descriptor = crate::operators::color_mean_match::descriptor();
    descriptor.config.operator_id = OperatorId::new(operator_id).unwrap();
    descriptor.config.parameter_contract = ParameterContract {
        schema: ParameterSchema::Object {
            fields: vec![
                ParameterField {
                    field_id: crate::domain::id::ParameterFieldId::new("input").unwrap(),
                    required: true,
                    schema: ParameterSchema::StageOutputReference {
                        expected_stage_output_type: StageOutputType(
                            "color_mean_match.output.v1".into(),
                        ),
                        expected_field_type: ExpressionType::Bool,
                    },
                },
                ParameterField {
                    field_id: crate::domain::id::ParameterFieldId::new("scale").unwrap(),
                    required: true,
                    schema: ParameterSchema::Int64 {
                        minimum: None,
                        maximum: None,
                    },
                },
            ],
        },
        schema_error_mapper: None,
        validation_rules: vec![],
    };
    descriptor.input_contract = InputContract {
        frame_access: crate::descriptor::FrameAccess::None,
        prior_outputs: vec![PriorOutputInputDescriptor {
            input_id: "source".into(),
            expected_stage_output_type: StageOutputType("color_mean_match.output.v1".into()),
            binding_parameter_path: field_path("input"),
            required: true,
        }],
        derived_artifacts: vec![DerivedArtifactRequirement {
            artifact_kind: "scaled_value".into(),
            parameter_bindings: vec![field_path("scale")],
            expected_type: ArtifactType::Int64,
        }],
    };
    descriptor.build_contract = BuildContract {
        typed_parameter_type: "SyntheticParameters",
        executable_operator_type: "SyntheticExecutable",
        builder: if panic_during_build {
            panicking_builder
        } else {
            synthetic_builder
        },
        postconditions: "immutable synthetic executable",
    };
    descriptor.parameter_error_codes.clear();
    descriptor
}

fn synthetic_stage(operator_id: &str, id: &str, source: &str, scale: i64) -> StageConfig {
    StageConfig {
        stage_id: StageId::new(id).unwrap(),
        display_name: format!("Stage {id}"),
        operator_id: OperatorId::new(operator_id).unwrap(),
        enabled: true,
        parameters: ParameterValue::Object(vec![
            (
                "input".into(),
                ParameterValue::Object(vec![
                    ("stage_id".into(), ParameterValue::String(source.into())),
                    ("field_id".into(), ParameterValue::String("matched".into())),
                ]),
            ),
            ("scale".into(), ParameterValue::Int64(scale)),
        ]),
    }
}

fn synthetic_artifact_producer(
    frame: &Frame,
    parameters: &[ArtifactParameter],
    _: &CancellationObserver,
) -> DerivedArtifactOutcome<i64> {
    let [ArtifactParameter::Int64(scale)] = parameters else {
        panic!("synthetic scale expected")
    };
    DerivedArtifactOutcome::Completed(Arc::new(i64::from(frame.image().pixels()[0]) * scale))
}

fn synthetic_artifact_descriptor() -> DerivedArtifactDescriptor {
    DerivedArtifactDescriptor::new(
        ArtifactKind::new("scaled_value"),
        ArtifactType::Int64,
        "one bound Int64 scale",
        vec!["artifact.scaled_value.execution.failed".into()],
        crate::descriptor::CancellationContract {
            observation_mode:
                crate::descriptor::CancellationObservationMode::BoundedByWholeInvocation,
            checkpoints: vec![],
            max_work_between_checkpoints: String::new(),
            max_cancel_latency: std::time::Duration::from_millis(1),
            cleanup_contract: "no retained values".into(),
        },
        synthetic_artifact_producer,
    )
}
fn synthetic_registry(descriptors: Vec<OperatorDescriptor>) -> OperatorRegistry {
    OperatorRegistry::new_with_artifacts(
        descriptors,
        vec![synthetic_artifact_descriptor()],
        crate::inspection_cancellation_grace_period_fixture(),
    )
}

fn config(stages: Vec<StageConfig>, rule: DecisionRule) -> InspectionSchemeConfig {
    InspectionSchemeConfig {
        scheme_id: SchemeId::new("plan_test").unwrap(),
        revision: 7,
        name: "Plan test".into(),
        channels: vec![ChannelConfig {
            channel_id: ChannelId::new("main").unwrap(),
            display_name: "Main".into(),
            stages,
        }],
        decision_rule: rule,
    }
}

fn color_stage(id: &str, enabled: bool) -> StageConfig {
    let f = |v| ParameterValue::Float64(FiniteF64::new(v).unwrap());
    StageConfig {
        stage_id: StageId::new(id).unwrap(),
        display_name: format!("Stage {id}"),
        operator_id: OperatorId::new("color_mean_match").unwrap(),
        enabled,
        parameters: ParameterValue::Object(vec![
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
                    ("v".into(), f(0.0)),
                ]),
            ),
            (
                "tolerance".into(),
                ParameterValue::Object(vec![
                    ("h_deg".into(), f(0.0)),
                    ("s".into(), f(0.0)),
                    ("v".into(), f(0.0)),
                ]),
            ),
        ]),
    }
}

fn shape_stage(id: &str, enabled: bool) -> StageConfig {
    use crate::shape::template::{EdgePoint, ShapeTemplate};

    let f = |value| ParameterValue::Float64(FiniteF64::new(value).unwrap());
    let template = crate::operators::shape_template_match::encode_template_parameter(
        &ShapeTemplate::new(1280, 720, (0..32).map(|x| EdgePoint { x, y: 0 }).collect()).unwrap(),
    )
    .unwrap();
    StageConfig {
        stage_id: StageId::new(id).unwrap(),
        display_name: format!("Shape {id}"),
        operator_id: OperatorId::new("shape_template_match").unwrap(),
        enabled,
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
            ("template".into(), template),
            ("low_threshold".into(), ParameterValue::Int64(112)),
            ("high_threshold".into(), ParameterValue::Int64(224)),
            ("maximum_translation_x_px".into(), ParameterValue::Int64(0)),
            ("maximum_translation_y_px".into(), ParameterValue::Int64(0)),
            ("maximum_rotation_deg".into(), f(0.0)),
            ("maximum_match_distance".into(), f(0.0)),
            ("minimum_edge_coverage".into(), f(1.0)),
            ("maximum_missing_ratio".into(), f(0.0)),
        ]),
    }
}

#[test]
fn enabled_shape_builds_and_disabled_shape_is_validated_but_omitted() {
    let registry = OperatorRegistry::formal(crate::inspection_cancellation_grace_period_fixture());
    let enabled = build_inspection_plan(
        &config(vec![shape_stage("shape", true)], DecisionRule::AlwaysPass),
        &registry,
    )
    .unwrap();
    assert_eq!(enabled.channels()[0].executable_stages().len(), 1);

    let disabled = build_inspection_plan(
        &config(vec![shape_stage("shape", false)], DecisionRule::AlwaysPass),
        &registry,
    )
    .unwrap();
    assert!(disabled.channels()[0].executable_stages().is_empty());

    let mut invalid = shape_stage("shape", false);
    invalid.parameters = ParameterValue::Object(vec![]);
    assert!(
        build_inspection_plan(&config(vec![invalid], DecisionRule::AlwaysPass), &registry).is_err()
    );
}

#[test]
fn shape_bool_and_float_decision_fields_bind_but_pose_fields_do_not() {
    let registry = OperatorRegistry::formal(crate::inspection_cancellation_grace_period_fixture());
    let reference = |field: &str| Expression::StageOutputRef {
        stage_id: StageId::new("shape").unwrap(),
        field_id: DecisionFieldId::new(field).unwrap(),
    };
    build_inspection_plan(
        &config(
            vec![shape_stage("shape", true)],
            DecisionRule::Expression(reference("matched")),
        ),
        &registry,
    )
    .unwrap();
    for field in ["score", "edge_coverage", "missing_ratio"] {
        let expression = Expression::Compare {
            operator: crate::config::ComparisonOperator::Ge,
            left: Box::new(reference(field)),
            right: Box::new(Expression::Literal(ExpressionValue::Float64(
                FiniteF64::new(0.0).unwrap(),
            ))),
        };
        build_inspection_plan(
            &config(
                vec![shape_stage("shape", true)],
                DecisionRule::Expression(expression),
            ),
            &registry,
        )
        .unwrap();
    }
    for field in ["translation_x", "translation_y", "rotation_deg", "missing"] {
        assert!(
            build_inspection_plan(
                &config(
                    vec![shape_stage("shape", true)],
                    DecisionRule::Expression(reference(field)),
                ),
                &registry,
            )
            .is_err()
        );
    }
}

#[test]
fn empty_and_disabled_schemes_build_without_publishing_stages() {
    for stages in [vec![], vec![color_stage("off", false)]] {
        let plan = build_inspection_plan(
            &config(stages, DecisionRule::AlwaysFail),
            &OperatorRegistry::formal(crate::inspection_cancellation_grace_period_fixture()),
        )
        .unwrap();
        assert!(plan.channels()[0].executable_stages().is_empty());
        assert!(matches!(
            plan.decision_rule(),
            ExecutableDecisionRule::AlwaysFail
        ));
        assert_eq!(plan.revision(), 7);
    }
}

#[test]
fn executable_stage_names_are_snapshotted_and_disabled_stages_are_omitted() {
    let mut first = color_stage("first", true);
    first.display_name = "Shared display name".into();
    let mut disabled = color_stage("disabled", false);
    disabled.display_name = "Not executable".into();
    let mut second = color_stage("second", true);
    second.display_name = "Shared display name".into();
    let mut source = config(vec![first, disabled, second], DecisionRule::AlwaysPass);

    let plan = build_inspection_plan(
        &source,
        &OperatorRegistry::formal(crate::inspection_cancellation_grace_period_fixture()),
    )
    .unwrap();
    source.channels[0].stages[0].display_name = "Changed after build".into();
    drop(source);

    assert_eq!(
        plan.channels()[0]
            .executable_stages()
            .iter()
            .map(|stage| (stage.stage_id().as_str(), stage.display_name()))
            .collect::<Vec<_>>(),
        [
            ("first", "Shared display name"),
            ("second", "Shared display name"),
        ]
    );
    let debug = format!("{:?}", plan.channels()[0].executable_stages()[0]);
    assert!(debug.contains("display_name: \"Shared display name\""));
    assert!(!debug.contains("operator:"));
}

#[test]
fn stages_and_expression_references_are_bound_in_stable_order() {
    let field_id = DecisionFieldId::new("matched").unwrap();
    let expression = Expression::StageOutputRef {
        stage_id: StageId::new("first").unwrap(),
        field_id: field_id.clone(),
    };
    let registry = OperatorRegistry::formal(crate::inspection_cancellation_grace_period_fixture());
    let mut first = color_stage("first", true);
    first.display_name = "First display".into();
    let mut second = color_stage("second", true);
    second.display_name = "Second display".into();
    let plan = build_inspection_plan(
        &config(
            vec![first, second],
            DecisionRule::Expression(expression.clone()),
        ),
        &registry,
    )
    .unwrap();
    drop(registry);
    assert_eq!(
        plan.channels()[0]
            .executable_stages()
            .iter()
            .map(|stage| stage.stage_id().as_str())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    assert_eq!(
        plan.channels()[0]
            .executable_stages()
            .iter()
            .map(ExecutableStage::display_name)
            .collect::<Vec<_>>(),
        ["First display", "Second display"]
    );
    let ExecutableDecisionRule::Expression {
        original,
        executable: ExecutableExpression::StageOutputRef(bound),
    } = plan.decision_rule()
    else {
        panic!("bound expression expected")
    };
    assert_eq!(original, &expression);
    assert_eq!(bound.executable_stage_index, 0);
    assert_eq!(bound.stage_id.as_str(), "first");
    assert_eq!(bound.decision_field_id, field_id);
}

#[test]
fn prior_output_and_artifact_parameters_are_statically_bound() {
    let registry = synthetic_registry(vec![
        crate::operators::color_mean_match::descriptor(),
        synthetic_descriptor("synthetic_consumer", false),
    ]);
    let plan = build_inspection_plan(
        &config(
            vec![
                color_stage("source", true),
                synthetic_stage("synthetic_consumer", "consumer", "source", 37),
            ],
            DecisionRule::AlwaysPass,
        ),
        &registry,
    )
    .unwrap();

    let consumer = &plan.channels()[0].executable_stages()[1];
    let [binding] = consumer.prior_outputs() else {
        panic!("one prior-output binding expected")
    };
    assert_eq!(binding.executable_stage_index, 0);
    assert_eq!(binding.stage_id.as_str(), "source");
    assert_eq!(
        binding.output_type,
        StageOutputType("color_mean_match.output.v1".into())
    );
    assert_eq!(binding.field_id.as_str(), "matched");
    assert_eq!(binding.field_type, ExpressionType::Bool);

    let [artifact] = consumer.artifact_keys() else {
        panic!("one artifact key expected")
    };
    assert_eq!(artifact.artifact_kind, "scaled_value");
    assert_eq!(artifact.artifact_type, ArtifactType::Int64);
    assert_eq!(artifact.parameters, [ArtifactParameter::Int64(37)]);
    // The executable-stage API exposes only its declared bindings, never an arbitrary StageId lookup.
    assert_eq!(consumer.prior_outputs().len(), 1);
}

#[test]
fn builder_panic_does_not_publish_a_partial_plan() {
    let registry = synthetic_registry(vec![
        crate::operators::color_mean_match::descriptor(),
        synthetic_descriptor("panicking_consumer", true),
    ]);
    let candidate = config(
        vec![
            color_stage("source", true),
            synthetic_stage("panicking_consumer", "consumer", "source", 1),
        ],
        DecisionRule::AlwaysPass,
    );

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        build_inspection_plan(&candidate, &registry)
    }));
    assert!(result.is_err());
}

#[test]
fn identical_artifact_keys_and_prior_indices_are_local_to_each_frame() {
    use crate::domain::{
        frame::{FrameSet, Rgb8Image},
        id::FrameIdGenerator,
        time::UtcTimestamp,
    };
    use crate::inspection::{
        cancellation::CancellationTrigger,
        core::inspect,
        result::{InspectionCoreOutcome, StageOutputValue},
    };
    let mut consumer = synthetic_descriptor("synthetic_consumer", false);
    consumer
        .execution_contract
        .error_codes
        .push(crate::descriptor::ExecutionErrorDescriptor {
            code: ARTIFACT_FAILURE.into(),
        });
    let registry = synthetic_registry(vec![
        crate::operators::color_mean_match::descriptor(),
        consumer,
    ]);
    let mut config = config(vec![], DecisionRule::AlwaysPass);
    let ids = FrameIdGenerator::new();
    let mut frames = Vec::new();
    config.channels = [("left", 0), ("right", 255)]
        .into_iter()
        .map(|(id, red)| {
            let channel_id = ChannelId::new(id).unwrap();
            let frame = Frame::new(
                ids.next(),
                UtcTimestamp::new(0, 0).unwrap(),
                Rgb8Image::try_from_packed_bytes(1, 1, vec![red, 0, 0]).unwrap(),
            );
            frames.push((channel_id.clone(), Arc::new(frame)));
            ChannelConfig {
                channel_id,
                display_name: "Same".into(),
                stages: vec![
                    color_stage(id, true),
                    synthetic_stage("synthetic_consumer", &format!("{id}_scaled"), id, 37),
                ],
            }
        })
        .collect();
    let plan =
        InspectionTaskPlan::Workpiece(Arc::new(build_inspection_plan(&config, &registry).unwrap()));
    let (_, observer) = CancellationTrigger::new();
    let InspectionCoreOutcome::Completed(output) =
        inspect(&FrameSet::new(frames).unwrap(), &plan, &observer)
    else {
        panic!("expected completed artifact consumers")
    };
    assert_eq!(
        output.channels[0].stage_outputs[1].output.fields[0].value,
        StageOutputValue::Bool(false)
    );
    assert_eq!(
        output.channels[1].stage_outputs[1].output.fields[0].value,
        StageOutputValue::Bool(true)
    );
}
