use super::*;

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
    let stale_worker = InspectionWorker::spawn_with_runner(stale_tx, Arc::new(|_| completed()));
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
        &InspectionActorProjection::Cancelling(old_metadata.clone(), CancellationReason::Timeout),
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
