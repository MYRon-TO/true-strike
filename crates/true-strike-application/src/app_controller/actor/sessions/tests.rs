use super::*;
use crate::{
    camera::fake::{FakeBarrier, FakeCaptureStep, MultiDeviceFakeFactory},
    domain::{
        id::{FrameIdGenerator, PairingIdGenerator},
        time::SystemUtcClock,
    },
};

#[tokio::test]
async fn batch_stop_keeps_interrupted_actor_alive_until_finish() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera")]);
    factory.push_script("a", [FakeCaptureStep::Fail]);
    let camera = CameraSessionDependencies::new(
        Arc::new(factory),
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );
    let (status, _) = watch::channel(CameraProjection::default());
    let mut store = ChannelFrameStore::default();
    let mut sessions = Sessions::default();
    sessions.begin(
        PairingIdGenerator::new().next(),
        PairingSource::Production("part".into()),
        &camera.factory.enumerate().unwrap(),
        &status,
    );
    let session = open_device(&camera, "a").await.unwrap();
    let projection = session.actor.client.projection();
    sessions
        .preview("a", Some(session), &mut store, &status)
        .unwrap();
    sessions.event(&mut store, &status).await;
    sessions.stop_all(status).await;
    assert!(!sessions.has_stops());
    assert!(sessions.releasing.is_empty());
    assert!(matches!(
        *projection.borrow(),
        CameraActorProjection::Stopped(_)
    ));
    assert!(projection.has_changed().is_ok());
    sessions.finish().await;
    assert!(projection.has_changed().is_err());
}

#[tokio::test]
async fn pending_camera_release_hits_actor_deadline_before_store_clear_or_completion() {
    use std::time::Duration;
    let mut sessions = Sessions::default();
    // A normal retirement can still be joining its driver when shutdown begins.
    sessions.releasing.spawn(std::future::pending());
    let config = crate::config::AppConfig::fixed();
    let time = Arc::new(crate::domain::time::SystemTimeDriver::new());
    let (inspection, worker) = crate::inspection::actor::spawn(
        Arc::new(SystemUtcClock),
        time.clone(),
        time,
        config.inspection_execution_timeout,
        config.inspection_cancellation_grace_period,
    );
    let projection = inspection.client.projection();
    let (receipts, mut stages) = mpsc::unbounded_channel();
    let mut deps = AppControllerShutdownDependencies::new(
        inspection.client,
        inspection.driver,
        worker,
        config,
    )
    .with_stage_receipts(receipts);
    deps.actor_close_deadline = Duration::from_millis(100);
    let (status, camera) = watch::channel(CameraProjection::default());
    let (_mailbox, commands) = mpsc::channel(1);
    let (first, response) = oneshot::channel();
    let (snapshots, state) = watch::channel(compose_snapshot(
        ApplicationLifecycle::ShuttingDown,
        None,
        CameraStatus::new(),
        &InspectionActorProjection::Idle,
        CommandStatus::Idle,
        &OperatorPresentationRegistry::default(),
    ));
    let task = tokio::spawn(shutdown::run_shutdown(
        sessions,
        ChannelFrameStore::default(),
        status,
        Timings::default(),
        commands,
        camera,
        projection,
        inspection.events,
        snapshots,
        AppState::Home(crate::app_controller::state::Home),
        deps,
        first,
    ));
    let panic = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap_err()
        .into_panic();
    assert!(
        panic
            .downcast_ref::<String>()
            .unwrap()
            .contains("camera actor close deadline")
    );
    assert_eq!(stages.recv().await, Some(ShutdownStage::InspectionIdle));
    assert_eq!(stages.recv().await, Some(ShutdownStage::WorkerClosed));
    assert_eq!(stages.recv().await, None);
    assert_eq!(state.borrow().lifecycle, ApplicationLifecycle::ShuttingDown);
    assert!(response.await.is_err());
}
#[tokio::test]
async fn delayed_interruption_completion_cannot_retire_same_device_reopened_as_binding() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera")]);
    factory.push_script("a", [FakeCaptureStep::Fail]);
    let gate = FakeBarrier::new();
    factory.push_script(
        "a",
        [FakeCaptureStep::Block(gate.clone()), FakeCaptureStep::Fail],
    );
    let camera = CameraSessionDependencies::new(
        Arc::new(factory),
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );
    let (status, _) = watch::channel(CameraProjection::default());
    let mut store = ChannelFrameStore::default();
    let mut sessions = Sessions::default();
    sessions.begin(
        PairingIdGenerator::new().next(),
        PairingSource::Production("part".into()),
        &camera.factory.enumerate().unwrap(),
        &status,
    );
    let session = open_device(&camera, "a").await.unwrap();
    let old = sessions
        .preview("a", Some(session), &mut store, &status)
        .unwrap();
    sessions.event(&mut store, &status).await;
    // Physically close the interrupted capture, but leave the retirement result queued.
    wait_stops(sessions.stops()).await;
    let channel_id = ChannelId::new("main").unwrap();
    let binding = CameraBinding {
        channel_id: channel_id.clone(),
        device_id: "a".into(),
    };
    let available = sessions.available(&mut store, &status);
    let mut batch = OpenBatch::open(camera, vec![binding], available)
        .await
        .unwrap();
    sessions.commit(&mut batch, &mut store, &status).unwrap();
    let new = sessions.bindings[&channel_id];
    assert_ne!(old, new);
    sessions.event(&mut store, &status).await;
    assert_eq!(sessions.bindings[&channel_id], new);
    assert_eq!(sessions.reader(&channel_id).unwrap().capture_id(), new);
    assert_eq!(
        status.borrow().channels[&channel_id].actor,
        CameraActorProjection::Capturing
    );
    gate.release();
    sessions.stop_all(status).await;
    sessions.finish().await;
}

#[tokio::test]
async fn interruption_after_open_rejects_whole_batch_and_preserves_existing_preview() {
    let (factory, _) = MultiDeviceFakeFactory::new([("a", "Camera"), ("b", "Camera")]);
    let keep = FakeBarrier::new();
    let fail = FakeBarrier::new();
    for (device, gate) in [("a", &keep), ("b", &fail)] {
        factory.push_script(
            device,
            [FakeCaptureStep::Block(gate.clone()), FakeCaptureStep::Fail],
        );
    }
    let camera = CameraSessionDependencies::new(
        Arc::new(factory),
        Arc::new(SystemUtcClock),
        Arc::new(FrameIdGenerator::new()),
    );
    let (status, _) = watch::channel(CameraProjection::default());
    let mut store = ChannelFrameStore::default();
    let mut sessions = Sessions::default();
    sessions.begin(
        PairingIdGenerator::new().next(),
        PairingSource::Production("part".into()),
        &camera.factory.enumerate().unwrap(),
        &status,
    );
    let session = open_device(&camera, "a").await.unwrap();
    let original = sessions
        .preview("a", Some(session), &mut store, &status)
        .unwrap();
    let bindings = ["a", "b"].map(|device| CameraBinding {
        channel_id: ChannelId::new(device).unwrap(),
        device_id: device.into(),
    });
    let available = sessions.available(&mut store, &status);
    let mut batch = OpenBatch::open(camera, bindings.to_vec(), available)
        .await
        .unwrap();
    let mut state = batch.opened[&batch.targets[1].1].actor.client.projection();
    fail.release();
    state
        .wait_for(|s| matches!(s, CameraActorProjection::Stopped(_)))
        .await
        .unwrap();
    assert_eq!(
        sessions.commit(&mut batch, &mut store, &status),
        Err(CameraUnavailable {
            channel_id: bindings[1].channel_id.clone(),
            reason: CameraUnavailableReason::CaptureInterrupted,
        })
    );
    assert_eq!(batch.opened.len(), 1);
    batch.rollback().await;
    assert!(sessions.bindings.is_empty());
    assert_eq!(sessions.active.len(), 1);
    assert_eq!(
        status.borrow().pairing.as_ref().unwrap().previews["a"].capture_id,
        original
    );
    keep.release();
    sessions.stop_all(status).await;
    sessions.finish().await;
}
