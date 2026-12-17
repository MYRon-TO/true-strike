use super::*;

use crate::config::{FiniteF64, ParameterValue, StageConfig};
use crate::domain::id::{OperatorId, StageId};
use crate::inspection::{
    result::{
        ChannelOutput, DecisionRuleKind, InspectionCoreOutcome, InspectionCoreOutput,
        InspectionDecision, InspectionError, ScopeResult, Visualization,
    },
    worker::InspectionWorker,
};

pub(super) fn completed() -> InspectionCoreOutcome {
    InspectionCoreOutcome::Completed(InspectionCoreOutput {
        scope_result: ScopeResult::Workpiece(InspectionDecision::Pass),
        channels: vec![ChannelOutput {
            channel_id: ChannelId::new("left").unwrap(),
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        }],
    })
}

pub(super) fn failed() -> InspectionCoreOutcome {
    InspectionCoreOutcome::Failed(InspectionError::DecisionEvaluationFailed {
        decision_rule_kind: DecisionRuleKind::AlwaysPass,
        code: "decision_rule.evaluation.failed".into(),
        diagnostic: "controlled failure".into(),
    })
}

pub(super) fn actor_with_outcome(
    outcome: InspectionCoreOutcome,
) -> (
    InspectionActorHandle,
    mpsc::UnboundedReceiver<WorkerOutputEnvelope>,
) {
    let (output_tx, output_rx) = mpsc::unbounded_channel();
    let worker = Arc::new(InspectionWorker::spawn_with_runner(
        output_tx,
        Arc::new(move |_| outcome.clone()),
    ));
    let time = Arc::new(ManualTimeDriver::new());
    let handle = spawn_with_worker(
        worker,
        Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
        time.clone(),
        time,
        Duration::from_secs(30),
        Duration::from_secs(10),
    );
    (handle, output_rx)
}

fn pinned_two_stage_request(
    session: crate::domain::id::ModeSessionId,
) -> (SubmitInspection, InspectionSchemeConfig, Vec<String>) {
    let names = vec!["Duplicate name".to_owned(), "Duplicate name".to_owned()];
    let f = |value| ParameterValue::Float64(FiniteF64::new(value).unwrap());
    let stage = |id: &str, name: String| StageConfig {
        stage_id: StageId::new(id).unwrap(),
        display_name: name,
        operator_id: OperatorId::new("color_mean_match").unwrap(),
        enabled: true,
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
    };
    let config = InspectionSchemeConfig {
        scheme_id: SchemeId::new("pinned_identity_test").unwrap(),
        revision: 1,
        name: "Pinned identity test".into(),
        channels: vec![
            ChannelConfig {
                channel_id: ChannelId::new("right").unwrap(),
                display_name: "Same".into(),
                stages: vec![stage("first", names[0].clone())],
            },
            ChannelConfig {
                channel_id: ChannelId::new("left").unwrap(),
                display_name: "Same".into(),
                stages: vec![stage("second", names[1].clone())],
            },
        ],
        decision_rule: DecisionRule::AlwaysPass,
    };
    let plan = Arc::new(
        build_inspection_plan(
            &config,
            &OperatorRegistry::new(
                vec![crate::operators::color_mean_match::descriptor()],
                Duration::from_secs(10),
            ),
        )
        .unwrap(),
    );
    let mut submitted = request(session);
    submitted.plan = InspectionTaskPlan::Workpiece(plan);
    let ids = FrameIdGenerator::new();
    submitted.frame_set = FrameSet::new(config.channels.iter().map(|c| {
        (
            c.channel_id.clone(),
            Arc::new(Frame::new(
                ids.next(),
                UtcTimestamp::new(1, 0).unwrap(),
                Rgb8Image::try_from_packed_bytes(1, 1, vec![0; 3]).unwrap(),
            )),
        )
    }))
    .unwrap();
    (submitted, config, names)
}

mod arbitration;
mod isolation;
mod presentation;
