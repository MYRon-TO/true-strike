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

#[test]
fn committed_channels_ignore_stale_writers_and_removal_after_reopen() {
    use true_strike::{
        domain::{
            frame::{Frame, Rgb8Image},
            id::ChannelId,
        },
        frame_store::ChannelFrameStore,
    };
    let mut store = ChannelFrameStore::default();
    let preview = store.reader();
    let channel = ChannelId::new("left").unwrap();
    let ids = FrameIdGenerator::new();
    let frame = || {
        Arc::new(Frame::new(
            ids.next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
        ))
    };
    let (old_writer, old) = latest_frame_store();
    old_writer.publish(frame());
    assert!(preview.latest(&channel).is_none());
    store.commit([(channel.clone(), old.clone())].into());
    let pinned = preview.latest(&channel).unwrap();

    let (writer, reopened) = latest_frame_store();
    store.commit([(channel.clone(), reopened.clone())].into());
    old_writer.publish(frame());
    assert_ne!(old.capture_id(), reopened.capture_id());
    assert!(preview.latest_for_capture(old.capture_id()).is_none());
    assert!(preview.latest(&channel).is_none());
    let fresh = frame();
    writer.publish(fresh.clone());
    assert!(!store.remove_if_current(&channel, &old));
    assert!(
        preview
            .latest_for_channel(&channel, old.capture_id())
            .is_none()
    );
    assert!(Arc::ptr_eq(
        &preview
            .latest_for_channel(&channel, reopened.capture_id())
            .unwrap(),
        &fresh
    ));
    assert!(Arc::ptr_eq(&preview.latest(&channel).unwrap(), &fresh));
    assert_ne!(fresh.frame_id(), pinned.frame_id());
    assert!(store.remove_if_current(&channel, &reopened));
    assert!(preview.latest(&channel).is_none());
}
