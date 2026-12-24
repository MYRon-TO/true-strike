use super::*;
use crate::{
    camera::fake::{FakeBarrier, FakeCaptureStep, MultiDeviceFakeFactory},
    domain::{
        id::{FrameIdGenerator, PairingIdGenerator},
        time::SystemUtcClock,
    },
};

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
