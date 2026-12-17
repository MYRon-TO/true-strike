use super::*;

use crate::descriptor::{
    OperatorRegistry, OutputContract, StageOutputFieldDescriptor, StageOutputType,
    VisualizationDescriptor,
};
use crate::domain::frame::Rgb8Image;
use crate::domain::id::{
    ChannelId, DecisionFieldId, FrameIdGenerator, OperatorId, SchemeId, StageId, StageOutputFieldId,
};
use crate::domain::time::UtcTimestamp;
use crate::inspection::cancellation::CancellationTrigger;
use crate::inspection::operator::{ExecutableOperator, OperatorExecutionError};
use crate::inspection::result::{
    Measurement, MeasurementUnit, MeasurementValue, PixelPoint, PixelPointSet, PixelRect,
    StageOutputField, VisualizationGeometry, VisualizationPrimitive, VisualizationSemantic,
};
use crate::inspection_plan::{
    BoundPriorOutput as PlanPriorOutput, ExecutableComparisonOperator, ExecutableExpressionValue,
    ExecutableStage, build_inspection_plan,
};
use crate::scheme_config::{
    ComparisonOperator, DecisionRule, ExpressionValue, InspectionSchemeConfig,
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
        channel_id: ChannelId::new("main").unwrap(),
        channel_index: 0,
        executable_stage_index: index,
        stage_id: StageId::new("source").unwrap(),
        decision_field_id: DecisionFieldId::new("value").unwrap(),
        output_field_id: StageOutputFieldId::new(field).unwrap(),
        value_type,
    }
}

fn frame() -> FrameSet {
    FrameSet::new([(
        ChannelId::new("main").unwrap(),
        Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(0, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
        )),
    )])
    .unwrap()
}

fn empty_plan(rule: DecisionRule) -> InspectionTaskPlan {
    InspectionTaskPlan::Workpiece(Arc::new(
        build_inspection_plan(
            &InspectionSchemeConfig {
                scheme_id: SchemeId::new("core_test").unwrap(),
                revision: 1,
                name: "Core test".into(),
                channels: vec![crate::config::ChannelConfig {
                    channel_id: ChannelId::new("main").unwrap(),
                    display_name: "Main".into(),
                    stages: vec![],
                }],
                decision_rule: rule,
            },
            &OperatorRegistry::formal(crate::inspection_cancellation_grace_period_fixture()),
        )
        .unwrap(),
    ))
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

mod contracts;
mod empty_plan;
mod stages;
