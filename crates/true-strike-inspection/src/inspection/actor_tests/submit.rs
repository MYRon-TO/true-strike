use super::*;

#[tokio::test]
async fn accepted_commits_running_before_response_and_busy_has_no_worker_side_effect() {
    let (handle, worker, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
    let session = ModeSessionIdGenerator::new().next();
    let accepted = handle.client.submit(request(session)).await;
    let metadata = match accepted {
        SubmitInspectionResponse::Accepted(value) => value,
        other => panic!("unexpected response: {other:?}"),
    };
    assert_eq!(metadata.inspection_id().get(), 1);
    assert_eq!(metadata.started_at(), UtcTimestamp::new(42, 7).unwrap());
    assert_eq!(
        *handle.client.projection().borrow(),
        InspectionActorProjection::Running(metadata.clone())
    );
    assert_eq!(worker.0.lock().unwrap().len(), 1);

    let rejected = channel_request(session);
    let InspectionTaskPlan::Channel(plan) = &rejected.plan else {
        unreachable!()
    };
    let weak_plan = Arc::downgrade(plan);
    let frame = Arc::downgrade(
        rejected
            .frame_set
            .get(&ChannelId::new("left").unwrap())
            .unwrap(),
    );
    assert_eq!(
        handle.client.submit(rejected).await,
        SubmitInspectionResponse::Busy(metadata)
    );
    assert_eq!(worker.0.lock().unwrap().len(), 1);
    assert!(frame.upgrade().is_none());
    assert!(weak_plan.upgrade().is_none());
    handle.driver.abort();
}

#[tokio::test]
async fn invalid_scope_kind_or_frame_set_never_reaches_worker() {
    let session = ModeSessionIdGenerator::new().next();
    let right = ChannelId::new("right").unwrap();
    let mut production_channel = channel_request(session);
    production_channel.inspection_kind = InspectionKind::Production;
    let mut wrong_channel = channel_request(session);
    wrong_channel.scope = InspectionScope::Channel(right.clone());
    let mut wrong_plan = channel_request(session);
    wrong_plan.scope = InspectionScope::Workpiece;
    let mut wrong_key = request(session);
    let left = ChannelId::new("left").unwrap();
    let frame = wrong_key.frame_set.get(&left).unwrap().clone();
    wrong_key.frame_set = FrameSet::new([(right.clone(), frame.clone())]).unwrap();
    let mut extra = request(session);
    extra.frame_set = FrameSet::new([(left, frame.clone()), (right, frame)]).unwrap();
    for invalid in [
        production_channel,
        wrong_channel,
        wrong_plan,
        wrong_key,
        extra,
    ] {
        let (handle, worker, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
        let client = handle.client;
        let response = tokio::spawn(async move { client.submit(invalid).await });
        assert!(response.await.unwrap_err().is_panic());
        assert!(handle.driver.await.unwrap_err().is_panic());
        assert!(worker.0.lock().unwrap().is_empty());
    }
}
