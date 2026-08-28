use super::*;

use crate::domain::id::{OperatorId, StageId};
use crate::inspection::{
    result::{
        DecisionRuleKind, InspectionCoreOutcome, InspectionCoreOutput, InspectionDecision,
        InspectionError, Visualization,
    },
    worker::InspectionWorker,
};
use crate::scheme::{FiniteF64, ParameterValue, StageConfig};

pub(super) fn completed() -> InspectionCoreOutcome {
    InspectionCoreOutcome::Completed(InspectionCoreOutput {
        decision: InspectionDecision::Pass,
        stage_outputs: vec![],
        measurements: vec![],
        defects: vec![],
        visualization: Visualization::None,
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
        stages: vec![
            stage("first", names[0].clone()),
            stage("second", names[1].clone()),
        ],
        decision_rule: DecisionRule::AlwaysPass,
    };
    let plan = Arc::new(
        build_inspection_plan(
            &config,
            &OperatorRegistry::new(
                vec![crate::scheme::operators::color_mean_match::descriptor()],
                Duration::from_secs(10),
            ),
        )
        .unwrap(),
    );
    let mut submitted = request(session);
    submitted.plan = plan;
    (submitted, config, names)
}

mod arbitration;
mod isolation;
mod presentation;
