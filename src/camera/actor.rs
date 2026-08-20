//! Serialized Camera Actor and its dedicated blocking capture thread.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    camera::{
        adapter::{CameraDeviceFactory, CapturedImage},
        message::{CameraActorProjection, StartCameraResponse},
    },
    domain::{
        frame::{Frame, Rgb8Image},
        id::FrameIdGenerator,
        time::UtcClock,
    },
    frame_store::LatestFrameWriter,
};

const MAILBOX_CAPACITY: usize = 2;
const CAPTURE_THREAD_NAME: &str = "camera-capture";

enum ActorMessage {
    Start(oneshot::Sender<StartCameraResponse>),
    Captured(CapturedImage),
    CaptureFailed,
}

/// Cloneable reliable request boundary for the Camera Actor.
#[derive(Clone)]
pub struct CameraActorClient {
    mailbox: mpsc::Sender<ActorMessage>,
    projection: watch::Receiver<CameraActorProjection>,
}

impl CameraActorClient {
    /// Starts the single camera capture loop.
    pub async fn start(&self) -> StartCameraResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(ActorMessage::Start(respond))
            .await
            .expect("camera actor mailbox closed unexpectedly");
        response.await.expect("camera actor dropped Start response")
    }

    /// Returns a latest-value projection receiver.
    #[must_use]
    pub fn projection(&self) -> watch::Receiver<CameraActorProjection> {
        self.projection.clone()
    }
}

/// A supervised Camera Actor task and its client boundary.
pub struct CameraActor {
    pub client: CameraActorClient,
    pub completion: JoinHandle<()>,
}

/// Spawns a Camera Actor in `NotStarted` with unique Store write ownership.
#[must_use]
pub fn spawn_camera_actor(
    writer: LatestFrameWriter,
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    frame_ids: FrameIdGenerator,
) -> CameraActor {
    let (mailbox, receiver) = mpsc::channel(MAILBOX_CAPACITY);
    let (projection, projection_receiver) = watch::channel(CameraActorProjection::NotStarted);
    let client = CameraActorClient {
        mailbox: mailbox.clone(),
        projection: projection_receiver,
    };
    let completion = tokio::spawn(run_actor(
        receiver, mailbox, projection, writer, factory, clock, frame_ids,
    ));
    CameraActor { client, completion }
}

async fn run_actor(
    mut receiver: mpsc::Receiver<ActorMessage>,
    mailbox: mpsc::Sender<ActorMessage>,
    projection: watch::Sender<CameraActorProjection>,
    writer: LatestFrameWriter,
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    frame_ids: FrameIdGenerator,
) {
    let mut state = CameraActorProjection::NotStarted;
    while let Some(message) = receiver.recv().await {
        match message {
            ActorMessage::Start(respond) => {
                assert_eq!(
                    state,
                    CameraActorProjection::NotStarted,
                    "StartCamera received after camera start"
                );
                let (started, started_receiver) = oneshot::channel();
                spawn_capture_thread(factory.clone(), clock.clone(), mailbox.clone(), started);
                started_receiver
                    .await
                    .expect("camera capture thread exited during initialization");
                state = CameraActorProjection::Capturing;
                projection
                    .send(state)
                    .expect("camera projection receivers closed unexpectedly");
                respond
                    .send(StartCameraResponse::CameraCapturing)
                    .expect("StartCamera requester dropped response");
            }
            ActorMessage::Captured(captured) => {
                assert_eq!(
                    state,
                    CameraActorProjection::Capturing,
                    "capture arrived before camera start"
                );
                let image = Rgb8Image::try_from_packed_bytes(
                    captured.width,
                    captured.height,
                    captured.pixels,
                )
                .expect("camera adapter produced a non-canonical RGB8 image");
                let frame = Arc::new(Frame::new(frame_ids.next(), captured.captured_at, image));
                writer.publish(frame);
            }
            ActorMessage::CaptureFailed => panic!("camera capture thread failed"),
        }
    }
    panic!("camera actor mailbox closed unexpectedly");
}

fn spawn_capture_thread(
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    mailbox: mpsc::Sender<ActorMessage>,
    started: oneshot::Sender<()>,
) {
    std::thread::Builder::new()
        .name(CAPTURE_THREAD_NAME.into())
        .spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let mut device = factory.start().expect("camera initialization failed");
                started
                    .send(())
                    .expect("camera actor dropped start boundary");
                loop {
                    let captured = device
                        .capture(clock.as_ref())
                        .expect("camera capture failed");
                    mailbox
                        .blocking_send(ActorMessage::Captured(captured))
                        .expect("camera actor mailbox closed during capture delivery");
                }
            }));
            if result.is_err() {
                mailbox
                    .blocking_send(ActorMessage::CaptureFailed)
                    .expect("camera actor mailbox closed during fatal delivery");
            }
        })
        .expect("failed to spawn camera capture thread");
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex},
        thread::ThreadId,
    };

    use crate::{
        camera::fake::{
            FakeBarrier, FakeCameraFactory, FakeCaptureStep, FakePixelFormat, FakeReceipt,
            FakeSourceImage,
        },
        domain::time::{UtcClockError, UtcTimestamp},
        frame_store::latest_frame_store,
    };

    use super::*;

    struct ScriptClock {
        values: Mutex<Vec<UtcTimestamp>>,
        thread_ids: Mutex<Vec<ThreadId>>,
    }

    impl ScriptClock {
        fn new(values: Vec<UtcTimestamp>) -> Self {
            Self {
                values: Mutex::new(values.into_iter().rev().collect()),
                thread_ids: Mutex::new(Vec::new()),
            }
        }
    }

    impl UtcClock for ScriptClock {
        fn now(&self) -> Result<UtcTimestamp, UtcClockError> {
            self.thread_ids
                .lock()
                .unwrap()
                .push(std::thread::current().id());
            self.values
                .lock()
                .unwrap()
                .pop()
                .ok_or(UtcClockError::OutOfRange)
        }
    }

    fn image(bytes: Vec<u8>) -> FakeCaptureStep {
        FakeCaptureStep::Image(FakeSourceImage {
            width: 1,
            height: 1,
            stride: 3,
            format: FakePixelFormat::Rgb8,
            bytes,
        })
    }

    fn spawn_test_actor(
        steps: impl IntoIterator<Item = FakeCaptureStep>,
        times: Vec<UtcTimestamp>,
    ) -> (
        CameraActor,
        crate::frame_store::LatestFrameReader,
        std::sync::mpsc::Receiver<FakeReceipt>,
        Arc<ScriptClock>,
    ) {
        let (factory, receipts) = FakeCameraFactory::scripted(steps, false);
        let (writer, reader) = latest_frame_store();
        let clock = Arc::new(ScriptClock::new(times));
        let actor = spawn_camera_actor(
            writer,
            Arc::new(factory),
            clock.clone(),
            FrameIdGenerator::new(),
        );
        (actor, reader, receipts, clock)
    }

    mod start {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn succeeds_without_waiting_for_first_frame_and_runs_off_tokio() {
            let barrier = FakeBarrier::new();
            let (actor, reader, receipts, _clock) =
                spawn_test_actor([FakeCaptureStep::Block(barrier.clone())], vec![]);
            let actor_thread = std::thread::current().id();

            assert_eq!(
                actor.client.start().await,
                StartCameraResponse::CameraCapturing
            );
            assert_eq!(
                *actor.client.projection().borrow(),
                CameraActorProjection::Capturing
            );
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Blocking);
            assert!(reader.latest().is_none());
            assert_ne!(std::thread::current().name(), Some(CAPTURE_THREAD_NAME));
            assert_eq!(std::thread::current().id(), actor_thread);

            actor.completion.abort();
            barrier.release();
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn repeated_start_is_fatal() {
            let barrier = FakeBarrier::new();
            let (actor, _, receipts, _) =
                spawn_test_actor([FakeCaptureStep::Block(barrier.clone())], vec![]);
            assert_eq!(
                actor.client.start().await,
                StartCameraResponse::CameraCapturing
            );
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Blocking);
            let second_client = actor.client.clone();
            let second = tokio::spawn(async move { second_client.start().await });
            assert!(actor.completion.await.unwrap_err().is_panic());
            assert!(second.await.unwrap_err().is_panic());
            barrier.release();
        }
    }

    mod capture {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn publishes_canonical_latest_frames_with_ids_independent_of_utc_order() {
            let barrier = FakeBarrier::new();
            let clock_times = vec![
                UtcTimestamp::new(20, 0).unwrap(),
                UtcTimestamp::new(10, 0).unwrap(),
            ];
            let (actor, reader, receipts, clock) = spawn_test_actor(
                [
                    image(vec![1, 2, 3]),
                    image(vec![4, 5, 6]),
                    FakeCaptureStep::Block(barrier.clone()),
                ],
                clock_times,
            );
            assert_eq!(
                actor.client.start().await,
                StartCameraResponse::CameraCapturing
            );
            for expected in [
                FakeReceipt::Started,
                FakeReceipt::ImageAcquired,
                FakeReceipt::ClockRead,
                FakeReceipt::Converted,
                FakeReceipt::ImageAcquired,
                FakeReceipt::ClockRead,
                FakeReceipt::Converted,
                FakeReceipt::Blocking,
            ] {
                assert_eq!(receipts.recv().unwrap(), expected);
            }
            while reader
                .latest()
                .is_none_or(|frame| frame.frame_id().get() < 2)
            {
                tokio::task::yield_now().await;
            }
            let latest = reader.latest().unwrap();
            assert_eq!(latest.frame_id().get(), 2);
            assert_eq!(latest.captured_at(), UtcTimestamp::new(10, 0).unwrap());
            assert_eq!(latest.image().width().get(), 1);
            assert_eq!(latest.image().height().get(), 1);
            assert_eq!(latest.image().pixels(), &[4, 5, 6]);
            assert!(
                clock
                    .thread_ids
                    .lock()
                    .unwrap()
                    .iter()
                    .all(|id| *id != std::thread::current().id())
            );

            actor.completion.abort();
            barrier.release();
        }
    }
}
