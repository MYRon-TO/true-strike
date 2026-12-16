use super::*;
use crate::{
    domain::id::ChannelId,
    frame_store::{CaptureInterrupted, ChannelFrameStore},
};
use std::{sync::mpsc::Receiver, time::Duration};

fn wait_for(receipts: &Receiver<FakeReceipt>, expected: FakeReceipt) {
    while receipts.recv_timeout(Duration::from_secs(5)).unwrap() != expected {}
}

fn spawn(factory: &MultiDeviceFakeFactory, ids: &Arc<FrameIdGenerator>) -> CameraSession {
    spawn_camera_session(
        Arc::new(factory.clone()),
        Arc::new(ScriptClock::new(vec![UtcTimestamp::new(1, 0).unwrap(); 4])),
        ids.clone(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interrupted_session_invalidates_before_close_while_peer_keeps_publishing() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "A"), ("b", "B")]);
    let ids = Arc::new(FrameIdGenerator::new());
    let open = FakeBarrier::new();
    let fail = FakeBarrier::new();
    let close = FakeBarrier::new();
    let replace = FakeBarrier::new();
    let late = FakeBarrier::new();
    let peer_close = FakeBarrier::new();
    let a_events = factory.push_controlled_script(
        "a",
        [
            image(vec![1; 3]),
            FakeCaptureStep::Block(fail.clone()),
            FakeCaptureStep::Fail,
        ],
        Some(open.clone()),
        Some(close.clone()),
    );
    let b_events = factory.push_controlled_script(
        "b",
        [
            image(vec![2; 3]),
            FakeCaptureStep::Block(replace.clone()),
            image(vec![3; 3]),
            FakeCaptureStep::Block(late.clone()),
            image(vec![4; 3]),
        ],
        None,
        Some(peer_close.clone()),
    );
    let a = spawn(&factory, &ids);
    let b = spawn(&factory, &ids);
    let opening = tokio::spawn({
        let client = a.actor.client.clone();
        async move { client.open("a".into()).await }
    });
    wait_for(&a_events, FakeReceipt::Opening);
    assert_eq!(
        b.actor.client.open("b".into()).await,
        OpenCameraResponse::CameraCapturing
    );
    wait_for(&b_events, FakeReceipt::Blocking);
    let mut store = ChannelFrameStore::default();
    let preview = store.reader();
    let [left, right] = ["left", "right"].map(|id| ChannelId::new(id).unwrap());
    assert!(preview.latest(&right).is_none());
    open.release();
    assert_eq!(opening.await.unwrap(), OpenCameraResponse::CameraCapturing);
    wait_for(&a_events, FakeReceipt::Blocking);
    store.commit(
        [
            (left.clone(), a.frames.clone()),
            (right.clone(), b.frames.clone()),
        ]
        .into(),
    );
    let pinned = a.frames.try_latest().unwrap().unwrap();
    let peer = preview.latest(&right).unwrap();
    assert_ne!(pinned.frame_id(), peer.frame_id());
    assert_eq!(peer.image().pixels(), &[2; 3]);

    fail.release();
    assert_eq!(
        a.stopping.await.unwrap(),
        CameraStopReason::CaptureInterrupted
    );
    assert!(matches!(a.frames.try_latest(), Err(CaptureInterrupted)));
    assert!(preview.latest(&left).is_none());
    wait_for(&a_events, FakeReceipt::Closing);
    let stopping = request_stop(&a.actor).await;
    assert!(!stopping.is_finished());
    assert_eq!(factory.counters().2, 2);
    replace.release();
    wait_for(&b_events, FakeReceipt::Blocking);
    let next = preview.latest(&right).unwrap();
    assert_eq!(next.image().pixels(), &[3; 3]);
    assert_ne!(next.frame_id(), peer.frame_id());
    assert_ne!(next.frame_id(), pinned.frame_id());
    close.release();
    assert_eq!(stopping.await.unwrap(), StopCameraResponse::CameraStopped);
    assert_eq!(factory.counters().2, 1);
    a.actor.shutdown.finish(a.actor.completion).await;
    assert_eq!(pinned.image().pixels(), &[1; 3]);

    let stopping = request_stop(&b.actor).await;
    late.release();
    assert_eq!(b.stopping.await.unwrap(), CameraStopReason::Requested);
    wait_for(&b_events, FakeReceipt::Closing);
    assert!(Arc::ptr_eq(&preview.latest(&right).unwrap(), &next));
    peer_close.release();
    assert_eq!(stopping.await.unwrap(), StopCameraResponse::CameraStopped);
    assert!(preview.latest(&right).is_none());
    b.actor.shutdown.finish(b.actor.completion).await;
    assert_eq!(factory.counters().2, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interruption_during_requested_stop_survives_reopen_as_a_session_local_notice() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "A")]);
    let ids = Arc::new(FrameIdGenerator::new());
    let fail = FakeBarrier::new();
    let first = FakeBarrier::new();
    let events = factory.push_controlled_script(
        "a",
        [
            image(vec![1; 3]),
            FakeCaptureStep::Block(fail.clone()),
            FakeCaptureStep::Fail,
        ],
        None,
        None,
    );
    let old = spawn(&factory, &ids);
    assert_eq!(
        old.actor.client.open("a".into()).await,
        OpenCameraResponse::CameraCapturing
    );
    wait_for(&events, FakeReceipt::Blocking);
    let stop = request_stop(&old.actor).await;
    fail.release();
    assert_eq!(stop.await.unwrap(), StopCameraResponse::CameraStopped);
    assert_eq!(
        *old.actor.client.projection().borrow(),
        CameraActorProjection::Stopped(CameraStopReason::CaptureInterrupted)
    );
    old.actor.shutdown.finish(old.actor.completion).await;
    assert_eq!(
        events
            .try_iter()
            .filter(|e| *e == FakeReceipt::Closed)
            .count(),
        1
    );

    let events = factory.push_controlled_script(
        "a",
        [FakeCaptureStep::Block(first.clone()), image(vec![2; 3])],
        None,
        None,
    );
    let new = spawn(&factory, &ids);
    assert_eq!(
        new.actor.client.open("a".into()).await,
        OpenCameraResponse::CameraCapturing
    );
    wait_for(&events, FakeReceipt::Blocking);
    assert_eq!(
        old.stopping.await.unwrap(),
        CameraStopReason::CaptureInterrupted
    );
    assert!(matches!(old.frames.try_latest(), Err(CaptureInterrupted)));
    assert!(matches!(new.frames.try_latest(), Ok(None)));
    let stop = request_stop(&new.actor).await;
    first.release();
    assert_eq!(stop.await.unwrap(), StopCameraResponse::CameraStopped);
    new.actor.shutdown.finish(new.actor.completion).await;
    assert_eq!(factory.counters(), (0, 2, 0));
}
