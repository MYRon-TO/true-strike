use super::*;

fn weak_inputs(
    task: &SubmitInspection,
) -> (
    std::sync::Weak<Frame>,
    std::sync::Weak<crate::plan::InspectionPlan>,
) {
    let InspectionTaskPlan::Workpiece(plan) = &task.plan else {
        unreachable!()
    };
    let frame = task
        .frame_set
        .get(&ChannelId::new("left").unwrap())
        .unwrap();
    (Arc::downgrade(frame), Arc::downgrade(plan))
}

#[tokio::test]
async fn cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout() {
    for outcome in [completed(), failed(), InspectionCoreOutcome::Cancelled] {
        let (mut handle, mut outputs) = actor_with_outcome(outcome);
        let (submitted, _, _) = pinned_two_stage_request(ModeSessionIdGenerator::new().next());
        let (weak_frame, weak_plan) = weak_inputs(&submitted);
        let metadata = match handle.client.submit(submitted).await {
            SubmitInspectionResponse::Accepted(metadata) => metadata,
            other => panic!("unexpected response: {other:?}"),
        };
        assert!(weak_frame.upgrade().is_some());
        assert!(weak_plan.upgrade().is_some());
        handle
            .client
            .mailbox
            .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                metadata.inspection_id(),
            )))
            .unwrap();
        let expected =
            InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::Timeout);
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
        assert!(weak_frame.upgrade().is_none());
        assert!(weak_plan.upgrade().is_none());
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
    let (completed_frame, completed_plan) = weak_inputs(&completed_request);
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
    let (cancelled_frame, cancelled_plan) = weak_inputs(&cancelled_request);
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
        &InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::Timeout),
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
        &InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::Timeout),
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
        &InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::Timeout),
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
