//! Immutable, all-or-nothing inspection-plan construction.

use std::sync::Arc;

use crate::domain::id::{
    ChannelId, DecisionFieldId, OperatorId, SchemeId, StageId, StageOutputFieldId,
};
pub use crate::execution_contracts::BoundArtifactKey;
use crate::execution_contracts::{
    ArtifactParameter, DerivedArtifactDescriptor, ExecutableOperator, FiniteF64, FrameAccess,
    OutputContract, StageOutputType,
};

use crate::builtin_operators::registry::OperatorRegistry;
use crate::scheme_config::error::AppCommandError;
use crate::scheme_config::model::{
    ChannelConfig, ComparisonOperator, DecisionRule, Expression, ExpressionType, ExpressionValue,
    InspectionSchemeConfig, ParameterValue,
};
use crate::scheme_config::validation::{validate_channel, validate_config};
use crate::scheme_config::{OperatorConfigDescriptor, OperatorDescriptorCatalog};

#[derive(Clone, Debug, PartialEq)]
pub struct BoundPriorOutput {
    pub input_id: String,
    /// Index among enabled stages of the owning channel, never a global index.
    pub executable_stage_index: usize,
    pub stage_id: StageId,
    pub output_type: StageOutputType,
    pub field_id: StageOutputFieldId,
    pub field_type: ExpressionType,
}

#[derive(Clone)]
pub struct ExecutableStage {
    stage_id: StageId,
    display_name: String,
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
            .field("display_name", &self.display_name)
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
    pub fn display_name(&self) -> &str {
        &self.display_name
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
        display_name: String,
        operator_id: OperatorId,
        output_contract: OutputContract,
        operator: Arc<dyn ExecutableOperator>,
        prior_outputs: Vec<BoundPriorOutput>,
    ) -> Self {
        Self {
            output_type: output_contract.stage_output_type.clone(),
            stage_id,
            display_name,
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
    pub channel_index: usize,
    pub channel_id: ChannelId,
    /// Index among enabled stages of the owning channel, never a global index.
    pub executable_stage_index: usize,
    pub stage_id: StageId,
    pub decision_field_id: DecisionFieldId,
    pub output_field_id: StageOutputFieldId,
    pub value_type: ExpressionType,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExecutableExpressionValue {
    Bool(bool),
    Int64(i64),
    Float64(FiniteF64),
    String(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutableComparisonOperator {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExecutableExpression {
    Literal(ExecutableExpressionValue),
    StageOutputRef(BoundDecisionField),
    Not(Box<Self>),
    And(Vec<Self>),
    Or(Vec<Self>),
    Compare {
        operator: ExecutableComparisonOperator,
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
pub struct ChannelPlan {
    scheme_id: SchemeId,
    revision: u64,
    channel_id: ChannelId,
    display_name: String,
    executable_stages: Vec<ExecutableStage>,
    artifact_descriptors: Vec<DerivedArtifactDescriptor>,
}

impl ChannelPlan {
    pub fn scheme_id(&self) -> &SchemeId {
        &self.scheme_id
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn channel_id(&self) -> &ChannelId {
        &self.channel_id
    }
    pub fn display_name(&self) -> &str {
        &self.display_name
    }
    pub fn executable_stages(&self) -> &[ExecutableStage] {
        &self.executable_stages
    }
    pub fn artifact_descriptors(&self) -> &[DerivedArtifactDescriptor] {
        &self.artifact_descriptors
    }
}

#[derive(Clone, Debug)]
pub struct InspectionPlan {
    scheme_id: SchemeId,
    revision: u64,
    channels: Vec<ChannelPlan>,
    decision_rule: ExecutableDecisionRule,
}

impl InspectionPlan {
    pub fn scheme_id(&self) -> &SchemeId {
        &self.scheme_id
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn channels(&self) -> &[ChannelPlan] {
        &self.channels
    }
    pub fn decision_rule(&self) -> &ExecutableDecisionRule {
        &self.decision_rule
    }
}

#[derive(Clone, Debug)]
pub enum InspectionTaskPlan {
    Channel(Arc<ChannelPlan>),
    Workpiece(Arc<InspectionPlan>),
}

impl InspectionTaskPlan {
    pub fn scheme_id(&self) -> &SchemeId {
        match self {
            Self::Channel(plan) => plan.scheme_id(),
            Self::Workpiece(plan) => plan.scheme_id(),
        }
    }
    pub fn revision(&self) -> u64 {
        match self {
            Self::Channel(plan) => plan.revision(),
            Self::Workpiece(plan) => plan.revision(),
        }
    }
    pub fn channels(&self) -> &[ChannelPlan] {
        match self {
            Self::Channel(plan) => std::slice::from_ref(plan),
            Self::Workpiece(plan) => plan.channels(),
        }
    }
    pub fn stages(&self) -> impl Iterator<Item = (&ChannelId, &ExecutableStage)> {
        self.channels().iter().flat_map(|channel| {
            channel
                .executable_stages()
                .iter()
                .map(move |stage| (channel.channel_id(), stage))
        })
    }
}

#[cfg(test)]
impl InspectionTaskPlan {
    pub(crate) fn synthetic(
        executable_stages: Vec<ExecutableStage>,
        decision_rule: ExecutableDecisionRule,
    ) -> Self {
        Self::Workpiece(Arc::new(InspectionPlan {
            scheme_id: SchemeId::new("synthetic_core").unwrap(),
            revision: 1,
            channels: vec![ChannelPlan {
                scheme_id: SchemeId::new("synthetic_core").unwrap(),
                revision: 1,
                channel_id: ChannelId::new("main").unwrap(),
                display_name: "Main".into(),
                executable_stages,
                artifact_descriptors: vec![],
            }],
            decision_rule,
        }))
    }
}

#[derive(Debug)]
pub struct InspectionPlanBuilder {
    registry: Arc<OperatorRegistry>,
}

impl InspectionPlanBuilder {
    #[must_use]
    pub fn new(registry: Arc<OperatorRegistry>) -> Self {
        Self { registry }
    }

    #[must_use]
    pub fn catalog(&self) -> &dyn OperatorDescriptorCatalog {
        self
    }

    pub fn build(
        &self,
        config: &InspectionSchemeConfig,
    ) -> Result<InspectionPlan, AppCommandError> {
        build_inspection_plan(config, &self.registry)
    }

    pub fn build_channel(
        &self,
        config: &InspectionSchemeConfig,
        channel_id: &ChannelId,
    ) -> Result<ChannelPlan, AppCommandError> {
        let channel = validate_channel(config, channel_id, self)?;
        Ok(compile_channel(config, channel, &self.registry))
    }
}

impl OperatorDescriptorCatalog for InspectionPlanBuilder {
    fn get(&self, operator_id: &OperatorId) -> Option<&OperatorConfigDescriptor> {
        OperatorDescriptorCatalog::get(self.registry.as_ref(), operator_id)
    }

    fn descriptors(&self) -> Box<dyn Iterator<Item = &OperatorConfigDescriptor> + '_> {
        OperatorDescriptorCatalog::descriptors(self.registry.as_ref())
    }
}

pub fn build_inspection_plan(
    config: &InspectionSchemeConfig,
    registry: &OperatorRegistry,
) -> Result<InspectionPlan, AppCommandError> {
    validate_config(config, registry)?;
    let channels: Vec<_> = config
        .channels
        .iter()
        .map(|channel| compile_channel(config, channel, registry))
        .collect();
    let decision_rule = match &config.decision_rule {
        DecisionRule::AlwaysPass => ExecutableDecisionRule::AlwaysPass,
        DecisionRule::AlwaysFail => ExecutableDecisionRule::AlwaysFail,
        DecisionRule::Expression(expression) => ExecutableDecisionRule::Expression {
            original: expression.clone(),
            executable: bind_expression(expression, &channels),
        },
    };
    Ok(InspectionPlan {
        scheme_id: config.scheme_id.clone(),
        revision: config.revision,
        channels,
        decision_rule,
    })
}

fn compile_channel(
    config: &InspectionSchemeConfig,
    channel: &ChannelConfig,
    registry: &OperatorRegistry,
) -> ChannelPlan {
    let mut stages =
        Vec::with_capacity(channel.stages.iter().filter(|stage| stage.enabled).count());
    for stage in channel.stages.iter().filter(|stage| stage.enabled) {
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
                        artifact_parameter_from_value(
                            value_at_path(&stage.parameters, path)
                                .expect("validated artifact binding path must resolve"),
                        )
                    })
                    .collect(),
            })
            .collect();
        let operator = (descriptor.build_contract.builder)(&stage.parameters);
        stages.push(ExecutableStage {
            stage_id: stage.stage_id.clone(),
            display_name: stage.display_name.clone(),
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
    ChannelPlan {
        channel_id: channel.channel_id.clone(),
        display_name: channel.display_name.clone(),
        scheme_id: config.scheme_id.clone(),
        revision: config.revision,
        executable_stages: stages,
        artifact_descriptors,
    }
}

fn artifact_parameter_from_value(value: &ParameterValue) -> ArtifactParameter {
    match value {
        ParameterValue::Null => ArtifactParameter::Null,
        ParameterValue::Bool(value) => ArtifactParameter::Bool(*value),
        ParameterValue::Int64(value) => ArtifactParameter::Int64(*value),
        ParameterValue::Float64(value) => ArtifactParameter::Float64(value.get().to_bits()),
        ParameterValue::String(value) => ArtifactParameter::String(value.clone()),
        ParameterValue::Array(values) => {
            ArtifactParameter::Array(values.iter().map(artifact_parameter_from_value).collect())
        }
        ParameterValue::Object(values) => ArtifactParameter::Object(
            values
                .iter()
                .map(|(name, value)| (name.clone(), artifact_parameter_from_value(value)))
                .collect(),
        ),
    }
}

fn bind_expression(expression: &Expression, channels: &[ChannelPlan]) -> ExecutableExpression {
    match expression {
        Expression::Literal(value) => ExecutableExpression::Literal(match value {
            ExpressionValue::Bool(value) => ExecutableExpressionValue::Bool(*value),
            ExpressionValue::Int64(value) => ExecutableExpressionValue::Int64(*value),
            ExpressionValue::Float64(value) => ExecutableExpressionValue::Float64(*value),
            ExpressionValue::String(value) => ExecutableExpressionValue::String(value.clone()),
        }),
        Expression::StageOutputRef { stage_id, field_id } => {
            let (channel_index, channel, index, stage) = channels
                .iter()
                .enumerate()
                .find_map(|(ci, channel)| {
                    channel
                        .executable_stages
                        .iter()
                        .enumerate()
                        .find(|(_, stage)| &stage.stage_id == stage_id)
                        .map(|(index, stage)| (ci, channel, index, stage))
                })
                .expect("validated decision stage must be executable");
            let decision = stage
                .output_contract
                .decision_fields
                .iter()
                .find(|field| &field.field_id == field_id)
                .expect("validated decision field must exist");
            ExecutableExpression::StageOutputRef(BoundDecisionField {
                channel_index,
                channel_id: channel.channel_id.clone(),
                executable_stage_index: index,
                stage_id: stage_id.clone(),
                decision_field_id: field_id.clone(),
                output_field_id: decision.output_field_id.clone(),
                value_type: decision.value_type,
            })
        }
        Expression::Not(value) => {
            ExecutableExpression::Not(Box::new(bind_expression(value, channels)))
        }
        Expression::And(values) => ExecutableExpression::And(
            values
                .iter()
                .map(|value| bind_expression(value, channels))
                .collect(),
        ),
        Expression::Or(values) => ExecutableExpression::Or(
            values
                .iter()
                .map(|value| bind_expression(value, channels))
                .collect(),
        ),
        Expression::Compare {
            operator,
            left,
            right,
        } => ExecutableExpression::Compare {
            operator: match operator {
                ComparisonOperator::Eq => ExecutableComparisonOperator::Eq,
                ComparisonOperator::Ne => ExecutableComparisonOperator::Ne,
                ComparisonOperator::Lt => ExecutableComparisonOperator::Lt,
                ComparisonOperator::Le => ExecutableComparisonOperator::Le,
                ComparisonOperator::Gt => ExecutableComparisonOperator::Gt,
                ComparisonOperator::Ge => ExecutableComparisonOperator::Ge,
            },
            left: Box::new(bind_expression(left, channels)),
            right: Box::new(bind_expression(right, channels)),
        },
    }
}

fn value_at_path<'a>(
    mut value: &'a ParameterValue,
    path: &crate::scheme_config::error::ParameterPath,
) -> Option<&'a ParameterValue> {
    use crate::scheme_config::error::ParameterPathSegment;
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
#[path = "tests.rs"]
mod tests;
