//! Immutable, all-or-nothing inspection-plan construction.

use std::sync::Arc;

use crate::domain::id::{DecisionFieldId, OperatorId, SchemeId, StageId, StageOutputFieldId};
use crate::inspection::{artifact::DerivedArtifactDescriptor, operator::ExecutableOperator};

use super::error::AppCommandError;
use super::model::{
    ComparisonOperator, DecisionRule, Expression, ExpressionType, ExpressionValue,
    InspectionSchemeConfig, ParameterValue,
};
use super::registry::{
    ArtifactType, FrameAccess, OperatorRegistry, OutputContract, StageOutputType,
};
use super::validation::validate_config;

#[derive(Clone, Debug, PartialEq)]
pub struct BoundPriorOutput {
    pub input_id: String,
    pub executable_stage_index: usize,
    pub stage_id: StageId,
    pub output_type: StageOutputType,
    pub field_id: StageOutputFieldId,
    pub field_type: ExpressionType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoundArtifactKey {
    pub artifact_kind: String,
    pub artifact_type: ArtifactType,
    pub parameters: Vec<ParameterValue>,
}

#[derive(Clone)]
pub struct ExecutableStage {
    stage_id: StageId,
    operator_id: OperatorId,
    output_type: StageOutputType,
    output_contract: OutputContract,
    operator: Arc<dyn ExecutableOperator>,
    frame_access: FrameAccess,
    prior_outputs: Vec<BoundPriorOutput>,
    artifact_keys: Vec<BoundArtifactKey>,
    artifact_wrapper_error_codes: Vec<String>,
}

impl std::fmt::Debug for ExecutableStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExecutableStage")
            .field("stage_id", &self.stage_id)
            .field("operator_id", &self.operator_id)
            .field("output_type", &self.output_type)
            .field("prior_outputs", &self.prior_outputs)
            .field("artifact_keys", &self.artifact_keys)
            .finish_non_exhaustive()
    }
}

impl ExecutableStage {
    pub fn stage_id(&self) -> &StageId {
        &self.stage_id
    }
    pub fn operator_id(&self) -> &OperatorId {
        &self.operator_id
    }
    pub fn output_type(&self) -> &StageOutputType {
        &self.output_type
    }
    pub fn output_contract(&self) -> &OutputContract {
        &self.output_contract
    }
    pub fn operator(&self) -> &Arc<dyn ExecutableOperator> {
        &self.operator
    }
    pub fn frame_access(&self) -> FrameAccess {
        self.frame_access
    }
    pub fn prior_outputs(&self) -> &[BoundPriorOutput] {
        &self.prior_outputs
    }
    pub fn artifact_keys(&self) -> &[BoundArtifactKey] {
        &self.artifact_keys
    }
    pub fn artifact_wrapper_error_codes(&self) -> &[String] {
        &self.artifact_wrapper_error_codes
    }

    #[cfg(test)]
    pub(crate) fn synthetic(
        stage_id: StageId,
        operator_id: OperatorId,
        output_contract: OutputContract,
        operator: Arc<dyn ExecutableOperator>,
        prior_outputs: Vec<BoundPriorOutput>,
    ) -> Self {
        Self {
            output_type: output_contract.stage_output_type.clone(),
            stage_id,
            operator_id,
            output_contract,
            operator,
            frame_access: FrameAccess::None,
            prior_outputs,
            artifact_keys: vec![],
            artifact_wrapper_error_codes: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoundDecisionField {
    pub executable_stage_index: usize,
    pub stage_id: StageId,
    pub decision_field_id: DecisionFieldId,
    pub output_field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExecutableExpression {
    Literal(ExpressionValue),
    StageOutputRef(BoundDecisionField),
    Not(Box<Self>),
    And(Vec<Self>),
    Or(Vec<Self>),
    Compare {
        operator: ComparisonOperator,
        left: Box<Self>,
        right: Box<Self>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExecutableDecisionRule {
    AlwaysPass,
    AlwaysFail,
    Expression {
        original: Expression,
        executable: ExecutableExpression,
    },
}

#[derive(Clone, Debug)]
pub struct InspectionPlan {
    scheme_id: SchemeId,
    revision: u64,
    executable_stages: Vec<ExecutableStage>,
    decision_rule: ExecutableDecisionRule,
    artifact_descriptors: Vec<DerivedArtifactDescriptor>,
}

impl InspectionPlan {
    pub fn scheme_id(&self) -> &SchemeId {
        &self.scheme_id
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn executable_stages(&self) -> &[ExecutableStage] {
        &self.executable_stages
    }
    pub fn decision_rule(&self) -> &ExecutableDecisionRule {
        &self.decision_rule
    }
    pub fn artifact_descriptors(&self) -> &[DerivedArtifactDescriptor] {
        &self.artifact_descriptors
    }
}

#[cfg(test)]
impl InspectionPlan {
    pub(crate) fn synthetic(
        executable_stages: Vec<ExecutableStage>,
        decision_rule: ExecutableDecisionRule,
    ) -> Self {
        Self {
            scheme_id: SchemeId::new("synthetic_core").unwrap(),
            revision: 1,
            executable_stages,
            decision_rule,
            artifact_descriptors: vec![],
        }
    }
}

pub fn build_inspection_plan(
    config: &InspectionSchemeConfig,
    registry: &OperatorRegistry,
) -> Result<InspectionPlan, AppCommandError> {
    validate_config(config, registry)?;
    let mut stages = Vec::with_capacity(config.stages.iter().filter(|stage| stage.enabled).count());
    for stage in config.stages.iter().filter(|stage| stage.enabled) {
        let descriptor = registry
            .descriptor(&stage.operator_id)
            .expect("validated operator disappeared from immutable registry");
        let prior_outputs = descriptor
            .input_contract
            .prior_outputs
            .iter()
            .filter_map(|input| {
                let Some(reference) =
                    value_at_path(&stage.parameters, &input.binding_parameter_path)
                else {
                    assert!(
                        !input.required,
                        "validated required prior-output binding path must resolve"
                    );
                    return None;
                };
                let (target_id, field_id) = reference_parts(reference);
                let (index, target) = stages
                    .iter()
                    .enumerate()
                    .find(|(_, target): &(usize, &ExecutableStage)| {
                        target.stage_id.as_str() == target_id
                    })
                    .expect("validated prior output must target an earlier executable stage");
                let field = target
                    .output_contract
                    .stage_output_fields
                    .iter()
                    .find(|field| field.field_id.as_str() == field_id)
                    .expect("validated prior-output field must exist");
                assert_eq!(
                    target.output_type, input.expected_stage_output_type,
                    "validated prior-output nominal type changed during construction"
                );
                Some(BoundPriorOutput {
                    input_id: input.input_id.clone(),
                    executable_stage_index: index,
                    stage_id: target.stage_id.clone(),
                    output_type: target.output_type.clone(),
                    field_id: field.field_id.clone(),
                    field_type: field.value_type,
                })
            })
            .collect();
        let artifact_keys = descriptor
            .input_contract
            .derived_artifacts
            .iter()
            .map(|requirement| BoundArtifactKey {
                artifact_kind: requirement.artifact_kind.clone(),
                artifact_type: requirement.expected_type.clone(),
                parameters: requirement
                    .parameter_bindings
                    .iter()
                    .map(|path| {
                        value_at_path(&stage.parameters, path)
                            .expect("validated artifact binding path must resolve")
                            .clone()
                    })
                    .collect(),
            })
            .collect();
        let operator = (descriptor.build_contract.builder)(&stage.parameters);
        stages.push(ExecutableStage {
            stage_id: stage.stage_id.clone(),
            operator_id: stage.operator_id.clone(),
            output_type: descriptor.output_contract.stage_output_type.clone(),
            output_contract: descriptor.output_contract.clone(),
            operator,
            frame_access: descriptor.input_contract.frame_access,
            prior_outputs,
            artifact_keys,
            artifact_wrapper_error_codes: descriptor
                .execution_contract
                .error_codes
                .iter()
                .map(|error| error.code.clone())
                .collect(),
        });
    }
    let decision_rule = match &config.decision_rule {
        DecisionRule::AlwaysPass => ExecutableDecisionRule::AlwaysPass,
        DecisionRule::AlwaysFail => ExecutableDecisionRule::AlwaysFail,
        DecisionRule::Expression(expression) => ExecutableDecisionRule::Expression {
            original: expression.clone(),
            executable: bind_expression(expression, &stages),
        },
    };
    let required_artifact_kinds: Vec<&str> = stages
        .iter()
        .flat_map(|stage| stage.artifact_keys.iter())
        .map(|key| key.artifact_kind.as_str())
        .collect();
    let artifact_descriptors = registry
        .artifact_descriptors()
        .filter(|descriptor| required_artifact_kinds.contains(&descriptor.artifact_kind.as_str()))
        .cloned()
        .collect();
    Ok(InspectionPlan {
        scheme_id: config.scheme_id.clone(),
        revision: config.revision,
        executable_stages: stages,
        decision_rule,
        artifact_descriptors,
    })
}

fn bind_expression(expression: &Expression, stages: &[ExecutableStage]) -> ExecutableExpression {
    match expression {
        Expression::Literal(value) => ExecutableExpression::Literal(value.clone()),
        Expression::StageOutputRef { stage_id, field_id } => {
            let (index, stage) = stages
                .iter()
                .enumerate()
                .find(|(_, stage)| &stage.stage_id == stage_id)
                .expect("validated decision stage must be executable");
            let decision = stage
                .output_contract
                .decision_fields
                .iter()
                .find(|field| &field.field_id == field_id)
                .expect("validated decision field must exist");
            ExecutableExpression::StageOutputRef(BoundDecisionField {
                executable_stage_index: index,
                stage_id: stage_id.clone(),
                decision_field_id: field_id.clone(),
                output_field_id: decision.output_field_id.clone(),
                value_type: decision.value_type,
            })
        }
        Expression::Not(value) => {
            ExecutableExpression::Not(Box::new(bind_expression(value, stages)))
        }
        Expression::And(values) => ExecutableExpression::And(
            values
                .iter()
                .map(|value| bind_expression(value, stages))
                .collect(),
        ),
        Expression::Or(values) => ExecutableExpression::Or(
            values
                .iter()
                .map(|value| bind_expression(value, stages))
                .collect(),
        ),
        Expression::Compare {
            operator,
            left,
            right,
        } => ExecutableExpression::Compare {
            operator: *operator,
            left: Box::new(bind_expression(left, stages)),
            right: Box::new(bind_expression(right, stages)),
        },
    }
}

fn value_at_path<'a>(
    mut value: &'a ParameterValue,
    path: &super::error::ParameterPath,
) -> Option<&'a ParameterValue> {
    use super::error::ParameterPathSegment;
    for segment in &path.segments {
        value = match (segment, value) {
            (ParameterPathSegment::Field(id), ParameterValue::Object(fields)) => fields
                .iter()
                .find(|(name, _)| name == id.as_str())
                .map(|(_, value)| value)?,
            (ParameterPathSegment::Index(index), ParameterValue::Array(values)) => {
                values.get(usize::try_from(*index).ok()?)?
            }
            (
                ParameterPathSegment::ReferenceStageId | ParameterPathSegment::ReferenceFieldId,
                _,
            ) => value,
            _ => return None,
        };
    }
    Some(value)
}

fn reference_parts(value: &ParameterValue) -> (&str, &str) {
    let ParameterValue::Object(fields) = value else {
        panic!("validated reference must be an object")
    };
    let get = |name| {
        fields
            .iter()
            .find_map(|(key, value)| (key == name).then_some(value))
            .and_then(|value| {
                if let ParameterValue::String(value) = value {
                    Some(value.as_str())
                } else {
                    None
                }
            })
            .expect("validated reference member must be a string")
    };
    (get("stage_id"), get("field_id"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::frame::Frame;
    use crate::inspection::artifact::{
        ArtifactKind, ArtifactParameter, DerivedArtifactDescriptor, DerivedArtifactOutcome,
    };
    use crate::inspection::cancellation::CancellationObserver;
    use crate::inspection::operator::{
        ExecutableOperator, OperatorExecutionContext, OperatorOutcome,
    };
    use crate::scheme::error::{ParameterPath, ParameterPathSegment};
    use crate::scheme::registry::{
        BuildContract, DerivedArtifactRequirement, InputContract, OperatorDescriptor,
        ParameterContract, ParameterField, ParameterSchema, PriorOutputInputDescriptor,
    };
    use crate::scheme::{FiniteF64, StageConfig};

    struct SyntheticExecutable;

    impl ExecutableOperator for SyntheticExecutable {
        fn execute(&self, _: OperatorExecutionContext<'_>) -> OperatorOutcome {
            panic!("synthetic plan-construction operator must not execute")
        }
    }

    fn synthetic_builder(_: &ParameterValue) -> Arc<dyn ExecutableOperator> {
        Arc::new(SyntheticExecutable)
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
        let mut descriptor = crate::scheme::operators::color_mean_match::descriptor();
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
            validation_rules: vec![],
        };
        descriptor.input_contract = InputContract {
            frame_access: crate::scheme::registry::FrameAccess::None,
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
        _: &Frame,
        parameters: &[ArtifactParameter],
        _: &CancellationObserver,
    ) -> DerivedArtifactOutcome<i64> {
        let [ArtifactParameter::Int64(scale)] = parameters else {
            panic!("synthetic scale expected")
        };
        DerivedArtifactOutcome::Completed(Arc::new(*scale))
    }

    fn synthetic_artifact_descriptor() -> DerivedArtifactDescriptor {
        DerivedArtifactDescriptor::new(
            ArtifactKind::new("scaled_value"),
            ArtifactType::Int64,
            "one bound Int64 scale",
            vec!["artifact.scaled_value.execution.failed".into()],
            crate::scheme::registry::CancellationContract {
                observation_mode:
                    crate::scheme::registry::CancellationObservationMode::BoundedByWholeInvocation,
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
            crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
        )
    }

    fn config(stages: Vec<StageConfig>, rule: DecisionRule) -> InspectionSchemeConfig {
        InspectionSchemeConfig {
            scheme_id: SchemeId::new("plan_test").unwrap(),
            revision: 7,
            name: "Plan test".into(),
            stages,
            decision_rule: rule,
        }
    }

    fn color_stage(id: &str, enabled: bool) -> StageConfig {
        let f = |v| ParameterValue::Float64(FiniteF64::new(v).unwrap());
        StageConfig {
            stage_id: StageId::new(id).unwrap(),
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

    #[test]
    fn empty_and_disabled_schemes_build_without_publishing_stages() {
        for stages in [vec![], vec![color_stage("off", false)]] {
            let plan = build_inspection_plan(
                &config(stages, DecisionRule::AlwaysFail),
                &OperatorRegistry::formal(),
            )
            .unwrap();
            assert!(plan.executable_stages().is_empty());
            assert!(matches!(
                plan.decision_rule(),
                ExecutableDecisionRule::AlwaysFail
            ));
            assert_eq!(plan.revision(), 7);
        }
    }

    #[test]
    fn stages_and_expression_references_are_bound_in_stable_order() {
        let field_id = DecisionFieldId::new("matched").unwrap();
        let expression = Expression::StageOutputRef {
            stage_id: StageId::new("first").unwrap(),
            field_id: field_id.clone(),
        };
        let registry = OperatorRegistry::formal();
        let plan = build_inspection_plan(
            &config(
                vec![color_stage("first", true), color_stage("second", true)],
                DecisionRule::Expression(expression.clone()),
            ),
            &registry,
        )
        .unwrap();
        drop(registry);
        assert_eq!(
            plan.executable_stages()
                .iter()
                .map(|stage| stage.stage_id().as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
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
        assert_eq!(bound.decision_field_id, field_id);
    }

    #[test]
    fn prior_output_and_artifact_parameters_are_statically_bound() {
        let registry = synthetic_registry(vec![
            crate::scheme::operators::color_mean_match::descriptor(),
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

        let consumer = &plan.executable_stages()[1];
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
        assert_eq!(artifact.parameters, [ParameterValue::Int64(37)]);
        // The executable-stage API exposes only its declared bindings, never an arbitrary StageId lookup.
        assert_eq!(consumer.prior_outputs().len(), 1);
    }

    #[test]
    fn builder_panic_does_not_publish_a_partial_plan() {
        let registry = synthetic_registry(vec![
            crate::scheme::operators::color_mean_match::descriptor(),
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
}
