        use super::*;
        use crate::inspection::{
            result::{
                DecisionRuleKind, InspectionCoreOutcome, InspectionCoreOutput, InspectionDecision,
                InspectionError, Visualization,
            },
            worker::InspectionWorker,
        };

        pub(super) fn completed() -> InspectionCoreOutcome {
            InspectionCoreOutcome::Completed(InspectionCoreOutput {
                decision: InspectionDecision::Pass,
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

        #[tokio::test]
        async fn running_completed_and_failed_publish_presentation_after_idle() {
            for (outcome, completed_expected) in [(completed(), true), (failed(), false)] {
                let (mut handle, mut outputs) = actor_with_outcome(outcome);
                let metadata = match handle
                    .client
                    .submit(request(ModeSessionIdGenerator::new().next()))
                    .await
                {
                    SubmitInspectionResponse::Accepted(metadata) => metadata,
                    other => panic!("unexpected response: {other:?}"),
                };
                handle
                    .client
                    .deliver_worker_output(outputs.recv().await.unwrap());
                let event = handle.events.recv().await.unwrap();
                assert_eq!(
                    *handle.client.projection().borrow(),
                    InspectionActorProjection::Idle
                );
                match event {
                    InspectionEvent::InspectionCompleted { presentation } if completed_expected => {
                        assert_eq!(presentation.metadata(), &metadata);
                        assert_eq!(presentation.frame().frame_id(), metadata.frame_id());
                    }
                    InspectionEvent::InspectionFailed { presentation } if !completed_expected => {
                        assert_eq!(presentation.metadata(), &metadata);
                        assert_eq!(presentation.frame().frame_id(), metadata.frame_id());
                    }
                    other => panic!("unexpected event: {other:?}"),
                }
                handle.driver.abort();
            }
        }

        #[tokio::test]
        async fn cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout() {
            for outcome in [completed(), failed(), InspectionCoreOutcome::Cancelled] {
                let (mut handle, mut outputs) = actor_with_outcome(outcome);
                let metadata = match handle
                    .client
                    .submit(request(ModeSessionIdGenerator::new().next()))
                    .await
                {
                    SubmitInspectionResponse::Accepted(metadata) => metadata,
                    other => panic!("unexpected response: {other:?}"),
                };
                handle
                    .client
                    .mailbox
                    .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                        metadata.inspection_id(),
                    )))
                    .unwrap();
                let expected = InspectionActorProjection::Cancelling(
                    metadata.clone(),
                    CancellationReason::Timeout,
                );
                yield_until_projection(&handle.client, &expected).await;
                handle
                    .client
                    .deliver_worker_output(outputs.recv().await.unwrap());
                let event = handle.events.recv().await.unwrap();
                assert_eq!(event, InspectionEvent::InspectionTimedOut { metadata });
                assert_eq!(
                    *handle.client.projection().borrow(),
                    InspectionActorProjection::Idle
                );
                assert!(handle.events.try_recv().is_err());
                handle.driver.abort();
            }
        }

        #[tokio::test]
        async fn mailbox_order_deterministically_arbitrates_outcome_and_deadlines() {
            // Outcome first: receiving the event is the processing barrier. A deadline
            // injected afterwards is stale and cannot change the committed Idle state.
            let (mut completed_handle, mut completed_outputs) = actor_with_outcome(completed());
            let completed_metadata = match completed_handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            completed_handle
                .client
                .deliver_worker_output(completed_outputs.recv().await.unwrap());
            assert!(matches!(
                completed_handle.events.recv().await,
                Some(InspectionEvent::InspectionCompleted { .. })
            ));
            completed_handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    completed_metadata.inspection_id(),
                )))
                .unwrap();
            let next = request(ModeSessionIdGenerator::new().next());
            assert!(matches!(
                completed_handle.client.submit(next).await,
                SubmitInspectionResponse::Accepted(_)
            ));
            assert!(completed_handle.events.try_recv().is_err());
            completed_handle.driver.abort();

            // Execution deadline first: projection observation is the processing
            // barrier, so a later Completed outcome is discarded as cancellation.
            let (mut timeout_handle, mut timeout_outputs) = actor_with_outcome(completed());
            let timeout_metadata = match timeout_handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            timeout_handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    timeout_metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &timeout_handle.client,
                &InspectionActorProjection::Cancelling(
                    timeout_metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            timeout_handle
                .client
                .deliver_worker_output(timeout_outputs.recv().await.unwrap());
            assert_eq!(
                timeout_handle.events.recv().await,
                Some(InspectionEvent::InspectionTimedOut {
                    metadata: timeout_metadata
                })
            );
            timeout_handle.driver.abort();
        }

        #[tokio::test]
        async fn presentations_own_resources_but_discarded_cancelling_payloads_release_them() {
            let completed_request = request(ModeSessionIdGenerator::new().next());
            let completed_frame = Arc::downgrade(&completed_request.frame);
            let completed_plan = Arc::downgrade(&completed_request.plan);
            let (mut completed_handle, mut completed_outputs) = actor_with_outcome(completed());
            completed_handle.client.submit(completed_request).await;
            assert!(completed_frame.upgrade().is_some());
            assert!(completed_plan.upgrade().is_some());
            completed_handle
                .client
                .deliver_worker_output(completed_outputs.recv().await.unwrap());
            let event = completed_handle.events.recv().await.unwrap();
            assert!(completed_frame.upgrade().is_some());
            assert!(completed_plan.upgrade().is_none());
            drop(event);
            assert!(completed_frame.upgrade().is_none());
            completed_handle.driver.abort();

            let cancelled_request = request(ModeSessionIdGenerator::new().next());
            let cancelled_frame = Arc::downgrade(&cancelled_request.frame);
            let cancelled_plan = Arc::downgrade(&cancelled_request.plan);
            let (mut cancelled_handle, mut cancelled_outputs) = actor_with_outcome(completed());
            let metadata = match cancelled_handle.client.submit(cancelled_request).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            cancelled_handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &cancelled_handle.client,
                &InspectionActorProjection::Cancelling(
                    metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            assert!(cancelled_frame.upgrade().is_some());
            assert!(cancelled_plan.upgrade().is_some());
            cancelled_handle
                .client
                .deliver_worker_output(cancelled_outputs.recv().await.unwrap());
            assert_eq!(
                cancelled_handle.events.recv().await,
                Some(InspectionEvent::InspectionTimedOut { metadata })
            );
            assert!(cancelled_frame.upgrade().is_none());
            assert!(cancelled_plan.upgrade().is_none());
            cancelled_handle.driver.abort();
        }

        #[tokio::test]
        async fn outcome_and_cancellation_deadline_are_arbitrated_in_both_mailbox_orders() {
            let (mut outcome_first, mut outputs) = actor_with_outcome(completed());
            let metadata = match outcome_first
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            outcome_first
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &outcome_first.client,
                &InspectionActorProjection::Cancelling(
                    metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            outcome_first
                .client
                .deliver_worker_output(outputs.recv().await.unwrap());
            assert_eq!(
                outcome_first.events.recv().await,
                Some(InspectionEvent::InspectionTimedOut {
                    metadata: metadata.clone()
                })
            );
            outcome_first
                .client
                .mailbox
                .send(ActorMessage::CancellationDeadline(
                    CancellationDeadlineElapsed(metadata.inspection_id()),
                ))
                .unwrap();
            assert!(matches!(
                outcome_first
                    .client
                    .submit(request(ModeSessionIdGenerator::new().next()))
                    .await,
                SubmitInspectionResponse::Accepted(_)
            ));
            outcome_first.driver.abort();

            let (deadline_first, mut outputs) = actor_with_outcome(completed());
            let metadata = match deadline_first
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            deadline_first
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &deadline_first.client,
                &InspectionActorProjection::Cancelling(
                    metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            deadline_first
                .client
                .mailbox
                .send(ActorMessage::CancellationDeadline(
                    CancellationDeadlineElapsed(metadata.inspection_id()),
                ))
                .unwrap();
            assert!(deadline_first.driver.await.is_err());
            drop(outputs.recv().await.unwrap());
        }

        #[tokio::test]
        async fn late_cancellation_after_completed_or_failed_event_cannot_change_next_task() {
            for outcome in [completed(), failed()] {
                let (mut handle, mut outputs) = actor_with_outcome(outcome);
                let sessions = ModeSessionIdGenerator::new();
                let old_session = sessions.next();
                handle.client.submit(request(old_session)).await;
                handle
                    .client
                    .deliver_worker_output(outputs.recv().await.unwrap());
                handle.events.recv().await.unwrap();

                let new_session = sessions.next();
                let new_metadata = match handle.client.submit(request(new_session)).await {
                    SubmitInspectionResponse::Accepted(metadata) => metadata,
                    other => panic!("unexpected response: {other:?}"),
                };
                handle
                    .client
                    .cancel_for_session(CancelInspectionForSession {
                        mode_session_id: old_session,
                    });
                assert_eq!(
                    handle.client.submit(request(new_session)).await,
                    SubmitInspectionResponse::Busy(new_metadata.clone())
                );
                assert_eq!(
                    *handle.client.projection().borrow(),
                    InspectionActorProjection::Running(new_metadata)
                );
                handle.driver.abort();
            }
        }

        #[tokio::test]
        async fn stale_output_deadlines_receipt_and_cancellation_are_isolated_from_next_task() {
            let (mut handle, mut outputs) = actor_with_outcome(completed());
            let sessions = ModeSessionIdGenerator::new();
            let old_session = sessions.next();
            let old_request = request(old_session);
            let stale_task_frame = Arc::clone(&old_request.frame);
            let stale_task_plan = Arc::clone(&old_request.plan);
            let old_metadata = match handle.client.submit(old_request).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            handle
                .client
                .deliver_worker_output(outputs.recv().await.unwrap());
            handle.events.recv().await.unwrap();

            let (stale_tx, mut stale_rx) = mpsc::unbounded_channel();
            let stale_worker =
                InspectionWorker::spawn_with_runner(stale_tx, Arc::new(|_| completed()));
            let (_, stale_observer) = CancellationTrigger::new();
            stale_worker
                .submit(ExecuteInspection {
                    metadata: old_metadata.clone(),
                    frame: stale_task_frame,
                    plan: stale_task_plan,
                    cancellation: stale_observer,
                })
                .unwrap();
            let stale_output = stale_rx.recv().await.unwrap();

            let new_session = sessions.next();
            let new_metadata = match handle.client.submit(request(new_session)).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            handle.client.deliver_worker_output(stale_output);
            handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    old_metadata.inspection_id(),
                )))
                .unwrap();
            handle
                .client
                .mailbox
                .send(ActorMessage::CancellationDeadline(
                    CancellationDeadlineElapsed(old_metadata.inspection_id()),
                ))
                .unwrap();
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: old_session,
                });
            assert_eq!(
                handle.client.submit(request(new_session)).await,
                SubmitInspectionResponse::Busy(new_metadata.clone())
            );
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(new_metadata)
            );
            assert!(handle.events.try_recv().is_err());
            stale_worker.close().await.unwrap();
            handle.driver.abort();
        }

        #[tokio::test]
        async fn cancelled_signal_from_previous_task_does_not_cancel_next_task() {
            let observed = Arc::new(Mutex::new(Vec::new()));
            let observed_by_runner = Arc::clone(&observed);
            let (output_tx, mut outputs) = mpsc::unbounded_channel();
            let worker = Arc::new(InspectionWorker::spawn_with_runner(
                output_tx,
                Arc::new(move |task| {
                    observed_by_runner
                        .lock()
                        .unwrap()
                        .push(task.cancellation.clone());
                    completed()
                }),
            ));
            let time = Arc::new(ManualTimeDriver::new());
            let mut handle = spawn_with_worker(
                worker,
                Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
                time.clone(),
                time,
                Duration::from_secs(30),
                Duration::from_secs(10),
            );
            let old_metadata = match handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    old_metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &handle.client,
                &InspectionActorProjection::Cancelling(
                    old_metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            handle
                .client
                .deliver_worker_output(outputs.recv().await.unwrap());
            handle.events.recv().await.unwrap();

            let new_metadata = match handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            let second_output = outputs.recv().await.unwrap();
            let observers = observed.lock().unwrap();
            assert!(observers[0].is_cancelled());
            assert!(!observers[1].is_cancelled());
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(new_metadata)
            );
            drop(observers);
            drop(second_output);
            handle.driver.abort();
        }
