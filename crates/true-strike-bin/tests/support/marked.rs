//! Dual-channel fixture: enumeration is right-first, unlike the product file.
use std::{
    sync::{Arc, mpsc::Receiver},
    time::Duration,
};
use true_strike_application::{
    app_controller::{binding::CameraBinding, message::ReturnHomeResponse},
    application::runtime::ApplicationPort,
    camera::{
        CameraActorProjection,
        fake::{
            FakeBarrier, FakeCaptureStep, FakePixelFormat, FakeReceipt, FakeSourceImage,
            MultiDeviceFakeFactory,
        },
    },
    domain::id::ChannelId,
};

pub const PRODUCT: &[u8] = include_bytes!("../../../../tests/fixtures/config/marked_part_v3.json");
pub const GREEN: [u8; 3] = [64, 128, 64];

pub fn binding(channel: &str, device: &str) -> CameraBinding {
    CameraBinding {
        channel_id: ChannelId::new(channel).unwrap(),
        device_id: device.into(),
    }
}

pub fn factory() -> Arc<MultiDeviceFakeFactory> {
    let (factory, _) = MultiDeviceFakeFactory::new([("b", "Camera"), ("a", "Camera")]);
    Arc::new(factory)
}

pub fn image(rgb: [u8; 3]) -> FakeCaptureStep {
    FakeCaptureStep::Image(FakeSourceImage {
        width: 10,
        height: 10,
        stride: 30,
        format: FakePixelFormat::Rgb8,
        bytes: rgb.repeat(100),
    })
}

// The next capture begins only after the preceding image has been published.
pub fn wait_blocked(events: &Receiver<FakeReceipt>) {
    while events.recv_timeout(Duration::from_secs(5)).unwrap() != FakeReceipt::Blocking {}
}

pub async fn return_home(app: &mut ApplicationPort, stop: FakeBarrier, count: usize) {
    let client = app.client.clone();
    let returning = tokio::spawn(async move { client.return_home().await });
    app.snapshots
        .wait_for(|s| {
            s.camera_status.len() == count
                && s.camera_status
                    .values()
                    .all(|status| matches!(status.actor, CameraActorProjection::Stopping(_)))
        })
        .await
        .unwrap();
    stop.release();
    assert_eq!(returning.await.unwrap(), ReturnHomeResponse::ReturnedHome);
}
