use super::*;

use std::sync::Mutex;

use crate::{
    config::model::{ChannelConfig, DecisionRule, InspectionSchemeConfig},
    descriptor::OperatorRegistry,
    domain::{
        frame::{Frame, FrameSet, Rgb8Image},
        id::{ChannelId, FrameIdGenerator, ModeSessionIdGenerator, SchemeId},
        time::{ManualTimeDriver, UtcClockError, UtcTimestamp},
    },
    inspection::{
        message::{InspectionKind, InspectionScope},
        result::{
            ChannelOutput, InspectionCoreOutcome, InspectionCoreOutput, InspectionDecision,
            ScopeResult, Visualization,
        },
    },
    plan::{InspectionTaskPlan, build_inspection_plan},
};

struct FixedUtc(UtcTimestamp);
impl UtcClock for FixedUtc {
    fn now(&self) -> Result<UtcTimestamp, UtcClockError> {
        Ok(self.0)
    }
}

#[derive(Default)]
struct MockWorker(Mutex<Vec<ExecuteInspection>>);
impl WorkerSubmission for MockWorker {
    fn submit(&self, task: ExecuteInspection) {
        self.0.lock().unwrap().push(task);
    }
}

fn request(session: crate::domain::id::ModeSessionId) -> SubmitInspection {
    request_with_rule(session, DecisionRule::AlwaysPass)
}

fn channel_request(session: crate::domain::id::ModeSessionId) -> SubmitInspection {
    let mut submitted = request(session);
    let [channel] = submitted.plan.channels() else {
        unreachable!()
    };
    submitted.scope = InspectionScope::Channel(channel.channel_id().clone());
    submitted.plan = InspectionTaskPlan::Channel(Arc::new(channel.clone()));
    submitted
}

fn request_with_rule(
    session: crate::domain::id::ModeSessionId,
    decision_rule: DecisionRule,
) -> SubmitInspection {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
    ));
    let frame_set = FrameSet::new([(ChannelId::new("left").unwrap(), frame)]).unwrap();
    let config = InspectionSchemeConfig {
        scheme_id: SchemeId::new("actor_test").unwrap(),
        revision: 9,
        name: "Actor test".into(),
        channels: vec![ChannelConfig {
            channel_id: ChannelId::new("left").unwrap(),
            display_name: "Left".into(),
            stages: vec![],
        }],
        decision_rule,
    };
    let plan = Arc::new(
        build_inspection_plan(
            &config,
            &OperatorRegistry::new(vec![], Duration::from_secs(10)),
        )
        .unwrap(),
    );
    SubmitInspection {
        mode_session_id: session,
        inspection_kind: InspectionKind::Test,
        scope: InspectionScope::Workpiece,
        frame_set,
        plan: InspectionTaskPlan::Workpiece(plan),
    }
}

fn test_actor(
    execution_timeout: Duration,
    cancellation_grace_period: Duration,
) -> (
    InspectionActorHandle,
    Arc<MockWorker>,
    Arc<ManualTimeDriver>,
) {
    let worker = Arc::new(MockWorker::default());
    let time = Arc::new(ManualTimeDriver::new());
    let handle = spawn_with_worker(
        worker.clone(),
        Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
        time.clone(),
        time.clone(),
        execution_timeout,
        cancellation_grace_period,
    );
    (handle, worker, time)
}

async fn yield_until_projection(
    client: &InspectionActorClient,
    expected: &InspectionActorProjection,
) {
    for _ in 0..20 {
        if &*client.projection().borrow() == expected {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("actor did not publish expected projection: {expected:?}");
}

#[tokio::test]
async fn production_worker_core_outputs_flow_directly_into_actor_mailbox() {
    let session = ModeSessionIdGenerator::new().next();
    for (submitted, expected_result) in [
        (
            request_with_rule(session, DecisionRule::AlwaysPass),
            ScopeResult::Workpiece(InspectionDecision::Pass),
        ),
        (
            request_with_rule(session, DecisionRule::AlwaysFail),
            ScopeResult::Workpiece(InspectionDecision::Fail),
        ),
        (channel_request(session), ScopeResult::ChannelTest),
    ] {
        let time = Arc::new(ManualTimeDriver::new());
        let (mut handle, worker) = spawn(
            Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
            time.clone(),
            time,
            std::time::Duration::from_secs(5),
            std::time::Duration::from_secs(1),
        );
        let scope = submitted.scope.clone();
        let metadata = match handle.client.submit(submitted).await {
            SubmitInspectionResponse::Accepted(metadata) => metadata,
            other => panic!("unexpected response: {other:?}"),
        };
        let event = handle.events.recv().await.unwrap();
        let presentation = match event {
            InspectionEvent::InspectionCompleted { presentation } => presentation,
            other => panic!("unexpected event: {other:?}"),
        };
        assert_eq!(presentation.metadata(), &metadata);
        assert_eq!(metadata.scope(), &scope);
        assert_eq!(
            presentation.outcome(),
            &InspectionPresentationOutcome::Completed(InspectionCoreOutput {
                scope_result: expected_result,
                channels: vec![ChannelOutput {
                    channel_id: ChannelId::new("left").unwrap(),
                    stage_outputs: vec![],
                    measurements: vec![],
                    defects: vec![],
                    visualization: Visualization::None
                }],
            })
        );
        assert_eq!(
            *handle.client.projection().borrow(),
            InspectionActorProjection::Idle
        );
        handle.client.close().await;
        worker.close().await.unwrap();
        handle.wait().await;
    }
}

#[tokio::test]
async fn shutdown_waiter_reports_original_return_home_reason_after_worker_termination() {
    let (handle, mut outputs) = outcomes::actor_with_outcome(InspectionCoreOutcome::Cancelled);
    let session = ModeSessionIdGenerator::new().next();
    let metadata = match handle.client.submit(request(session)).await {
        SubmitInspectionResponse::Accepted(metadata) => metadata,
        other => panic!("unexpected response: {other:?}"),
    };
    handle
        .client
        .cancel_for_session(CancelInspectionForSession {
            mode_session_id: session,
        });
    yield_until_projection(
        &handle.client,
        &InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::ReturnHome),
    )
    .await;
    let shutdown = tokio::spawn({
        let client = handle.client.clone();
        async move {
            client
                .cancel_current_for_shutdown(CancelCurrentForShutdown)
                .await
        }
    });
    tokio::task::yield_now().await;
    assert!(!shutdown.is_finished());
    handle
        .client
        .deliver_worker_output(outputs.recv().await.unwrap());
    assert_eq!(
        shutdown.await.unwrap(),
        CancelCurrentForShutdownResponse::InspectionBecameIdle(Some(TerminatedTask {
            inspection_id: metadata.inspection_id(),
            fixed_cancellation_reason: CancellationReason::ReturnHome,
        }))
    );
    assert_eq!(
        *handle.client.projection().borrow(),
        InspectionActorProjection::Idle
    );
    handle.driver.abort();
}

mod cancellation;
mod close;
mod outcomes;
mod shutdown_outcomes;
mod submit;
mod timers;
