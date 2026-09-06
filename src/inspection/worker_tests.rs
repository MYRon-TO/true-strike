use super::*;

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::domain::frame::{Frame, Rgb8Image};
use crate::domain::id::{
    FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId,
};
use crate::domain::time::UtcTimestamp;
use crate::inspection::cancellation::CancellationTrigger;
use crate::inspection::message::{InspectionKind, InspectionMetadata};
use crate::inspection::result::{InspectionCoreOutput, InspectionDecision, Visualization};
use crate::inspection_plan::build_inspection_plan;
use crate::scheme::model::{DecisionRule, InspectionSchemeConfig};
use crate::scheme::registry::OperatorRegistry;

fn task() -> ExecuteInspection {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(0, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
    ));
    let plan = Arc::new(
        build_inspection_plan(
            &InspectionSchemeConfig {
                scheme_id: SchemeId::new("worker_test").unwrap(),
                revision: 1,
                name: "Worker test".into(),
                stages: vec![],
                decision_rule: DecisionRule::AlwaysPass,
            },
            &OperatorRegistry::formal(crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD),
        )
        .unwrap(),
    );
    let (_, cancellation) = CancellationTrigger::new();
    ExecuteInspection {
        metadata: InspectionMetadata::new(
            InspectionIdGenerator::new().next(),
            ModeSessionIdGenerator::new().next(),
            InspectionKind::Test,
            frame.frame_id(),
            plan.scheme_id().clone(),
            plan.revision(),
            UtcTimestamp::new(1, 0).unwrap(),
        ),
        frame,
        plan,
        cancellation,
    }
}

fn completed() -> InspectionCoreOutcome {
    InspectionCoreOutcome::Completed(InspectionCoreOutput {
        decision: InspectionDecision::Pass,
        stage_outputs: vec![],
        measurements: vec![],
        defects: vec![],
        visualization: Visualization::None,
    })
}

#[tokio::test]
async fn maps_all_core_outcomes_once_without_retry_on_named_thread() {
    let outcomes = [
        completed(),
        InspectionCoreOutcome::Failed(
            crate::inspection::result::InspectionError::DecisionEvaluationFailed {
                decision_rule_kind: crate::inspection::result::DecisionRuleKind::AlwaysPass,
                code: "failed".into(),
                diagnostic: "controlled".into(),
            },
        ),
        InspectionCoreOutcome::Cancelled,
    ];
    for expected in outcomes {
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_for_runner = Arc::clone(&calls);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let runner_outcome = expected.clone();
        let worker = InspectionWorker::spawn_with_runner(
            tx,
            Arc::new(move |_| {
                assert_eq!(thread::current().name(), Some(WORKER_THREAD_NAME));
                calls_for_runner.fetch_add(1, Ordering::SeqCst);
                runner_outcome.clone()
            }),
        );
        worker.submit(task()).unwrap();
        let envelope = rx.recv().await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        match (&expected, &envelope.outcome) {
            (InspectionCoreOutcome::Completed(_), WorkerOutcome::Completed(_, _))
            | (InspectionCoreOutcome::Failed(_), WorkerOutcome::Failed(_, _))
            | (InspectionCoreOutcome::Cancelled, WorkerOutcome::Cancelled(_)) => {}
            _ => panic!("core outcome was mapped to the wrong worker outcome"),
        }
        assert!(rx.try_recv().is_err());
        envelope.receipt.acknowledge().unwrap();
        worker.close().await.unwrap();
    }
}

#[tokio::test]
async fn pending_output_guards_submission_and_close_until_acknowledged() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let worker = InspectionWorker::spawn_with_runner(tx, Arc::new(|_| completed()));
    worker.submit(task()).unwrap();
    assert_eq!(worker.submit(task()), Err(WorkerProtocolError::NotIdle));
    let envelope = rx.recv().await.unwrap();
    assert_eq!(worker.close().await, Err(WorkerProtocolError::NotIdle));
    let duplicate = envelope.receipt.clone();
    envelope.receipt.acknowledge().unwrap();
    assert_eq!(
        duplicate.acknowledge(),
        Err(WorkerProtocolError::DuplicateReceipt)
    );
    worker.submit(task()).unwrap();
    let envelope = rx.recv().await.unwrap();
    envelope.receipt.acknowledge().unwrap();
    worker.close().await.unwrap();
}

#[tokio::test]
async fn rejected_and_completed_tasks_release_frame_and_plan_resources_at_worker_boundaries() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let worker = InspectionWorker::spawn_with_runner(tx, Arc::new(|_| completed()));

    let accepted = task();
    let accepted_frame = Arc::downgrade(&accepted.frame);
    let accepted_plan = Arc::downgrade(&accepted.plan);
    worker.submit(accepted).unwrap();

    let rejected = task();
    let rejected_frame = Arc::downgrade(&rejected.frame);
    let rejected_plan = Arc::downgrade(&rejected.plan);
    assert_eq!(worker.submit(rejected), Err(WorkerProtocolError::NotIdle));
    assert!(rejected_frame.upgrade().is_none());
    assert!(rejected_plan.upgrade().is_none());

    let envelope = rx.recv().await.unwrap();
    assert!(accepted_frame.upgrade().is_none());
    assert!(accepted_plan.upgrade().is_none());
    envelope.receipt.acknowledge().unwrap();
    worker.close().await.unwrap();
}

#[tokio::test]
async fn close_waits_for_thread_exit_and_is_idempotent() {
    let (tx, _rx) = mpsc::unbounded_channel();
    let worker = InspectionWorker::spawn(tx);
    let first = tokio::spawn({
        let worker = worker.clone();
        async move { worker.close().await }
    });
    let second = tokio::spawn({
        let worker = worker.clone();
        async move { worker.close().await }
    });
    assert_eq!(first.await.unwrap().unwrap(), InspectionWorkerClosed);
    assert_eq!(second.await.unwrap().unwrap(), InspectionWorkerClosed);
    assert_eq!(worker.close().await.unwrap(), InspectionWorkerClosed);
    assert_eq!(
        worker.submit(task()),
        Err(WorkerProtocolError::ClosingOrClosed)
    );
}

#[tokio::test]
async fn output_sink_panic_is_persisted_for_concurrent_and_late_close() {
    let worker = InspectionWorker::spawn_with_runner_and_sink(
        Arc::new(|_| panic!("controlled output sink panic")),
        Arc::new(|_| completed()),
    );
    let mut completion = worker.inner.completion.subscribe();
    worker.submit(task()).unwrap();
    completion
        .wait_for(|state| *state == WorkerCloseCompletion::Fatal)
        .await
        .unwrap();

    let first = tokio::spawn({
        let worker = worker.clone();
        async move { worker.close().await }
    });
    let second = tokio::spawn({
        let worker = worker.clone();
        async move { worker.close().await }
    });
    assert!(first.await.is_err());
    assert!(second.await.is_err());
    assert!(
        tokio::spawn(async move { worker.close().await })
            .await
            .is_err()
    );
}
