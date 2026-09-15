use std::sync::Arc;

use true_strike_application as true_strike;

use true_strike::{
    camera::{
        actor::spawn_camera_actor,
        adapter::{CameraDevice, CameraDeviceFactory, CameraOpenError},
        message::{CameraActorProjection, StopCameraResponse},
    },
    domain::{
        id::FrameIdGenerator,
        time::{UtcClock, UtcClockError, UtcTimestamp},
    },
    frame_store::latest_frame_store,
};

struct UnusedFactory;

impl CameraDeviceFactory for UnusedFactory {
    fn open(&self, _device_id: &str) -> Result<Box<dyn CameraDevice>, CameraOpenError> {
        panic!("NotStarted stop must not initialize a camera")
    }
}

struct UnusedClock;

impl UtcClock for UnusedClock {
    fn now(&self) -> Result<UtcTimestamp, UtcClockError> {
        panic!("NotStarted stop must not read the clock")
    }
}

#[tokio::test]
async fn not_started_stop_is_idempotent_without_allocating_camera_resources() {
    let (writer, reader) = latest_frame_store();
    let actor = spawn_camera_actor(
        writer,
        Arc::new(UnusedFactory),
        Arc::new(UnusedClock),
        FrameIdGenerator::new(),
    );

    assert_eq!(
        actor.client.stop().await,
        StopCameraResponse::CameraWasNotStarted
    );
    assert_eq!(
        actor.client.stop().await,
        StopCameraResponse::CameraWasNotStarted
    );
    assert_eq!(
        *actor.client.projection().borrow(),
        CameraActorProjection::NotStarted
    );
    assert!(reader.latest().is_none());

    actor.completion.abort();
}
