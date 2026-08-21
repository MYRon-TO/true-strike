use super::*;

    use std::sync::Mutex;

    use crate::{
        domain::{
            frame::{Frame, Rgb8Image},
            id::{FrameIdGenerator, ModeSessionIdGenerator, SchemeId},
            time::{ManualTimeDriver, UtcClockError, UtcTimestamp},
        },
        inspection::{
            message::InspectionKind,
            result::{
                InspectionCoreOutcome, InspectionCoreOutput, InspectionDecision, Visualization,
            },
        },
        scheme::{
            model::{DecisionRule, InspectionSchemeConfig},
            plan::build_inspection_plan,
            registry::OperatorRegistry,
        },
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

    fn request_with_rule(
        session: crate::domain::id::ModeSessionId,
        decision_rule: DecisionRule,
    ) -> SubmitInspection {
        let frame = Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
        ));
        let config = InspectionSchemeConfig {
            scheme_id: SchemeId::new("actor_test").unwrap(),
            revision: 9,
            name: "Actor test".into(),
            stages: vec![],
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
            frame,
            plan,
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
        for (rule, expected_decision) in [
            (DecisionRule::AlwaysPass, InspectionDecision::Pass),
            (DecisionRule::AlwaysFail, InspectionDecision::Fail),
        ] {
            let time = Arc::new(ManualTimeDriver::new());
            let (mut handle, worker) = spawn(
                Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
                time.clone(),
                time,
            );
            let metadata = match handle
                .client
                .submit(request_with_rule(
                    ModeSessionIdGenerator::new().next(),
                    rule,
                ))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            let event = handle.events.recv().await.unwrap();
            let presentation = match event {
                InspectionEvent::InspectionCompleted { presentation } => presentation,
                other => panic!("unexpected event: {other:?}"),
            };
            assert_eq!(presentation.metadata(), &metadata);
            assert_eq!(
                presentation.outcome(),
                &InspectionPresentationOutcome::Completed(InspectionCoreOutput {
                    decision: expected_decision,
                    measurements: vec![],
                    defects: vec![],
                    visualization: Visualization::None,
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
            &InspectionActorProjection::Cancelling(
                metadata.clone(),
                CancellationReason::ReturnHome,
            ),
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

mod submit;
mod timers;
mod cancellation;
mod outcomes;
mod shutdown_outcomes;
mod close;
