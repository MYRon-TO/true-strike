//! Serialized Camera Actor and its dedicated blocking capture thread.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle as ThreadJoinHandle,
};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    camera::{
        adapter::{CameraDeviceFactory, CapturedImage},
        message::{
            CameraActorProjection, CameraStartRejectReason, StartCameraResponse, StopCameraResponse,
        },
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
    Stop(oneshot::Sender<StopCameraResponse>),
    Captured(CapturedImage, oneshot::Sender<()>),
    CaptureThreadFinished(bool),
    Finish(oneshot::Sender<()>),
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

    /// Stops capture and waits until the device is closed and its thread is joined.
    pub async fn stop(&self) -> StopCameraResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(ActorMessage::Stop(respond))
            .await
            .expect("camera actor mailbox closed unexpectedly");
        response.await.expect("camera actor dropped Stop response")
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
    pub shutdown: CameraActorShutdown,
}

/// Shutdown-only capability that releases the stopped Actor's communication boundary.
pub struct CameraActorShutdown {
    mailbox: mpsc::Sender<ActorMessage>,
}

impl CameraActorShutdown {
    /// Requires `Stopped`, then waits for the Actor driver to exit normally.
    pub async fn finish(self, completion: JoinHandle<()>) {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(ActorMessage::Finish(respond))
            .await
            .expect("camera actor mailbox closed before shutdown release");
        response
            .await
            .expect("camera actor dropped shutdown release response");
        completion
            .await
            .expect("camera actor driver panicked or was cancelled");
    }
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
        receiver,
        mailbox.clone(),
        projection,
        writer,
        factory,
        clock,
        frame_ids,
    ));
    let shutdown = CameraActorShutdown { mailbox };
    CameraActor {
        client,
        completion,
        shutdown,
    }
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
    let mut stop_signal: Option<Arc<AtomicBool>> = None;
    let mut capture_thread: Option<ThreadJoinHandle<()>> = None;
    let mut stop_waiters = Vec::new();
    while let Some(message) = receiver.recv().await {
        match message {
            ActorMessage::Start(respond) => match state {
                CameraActorProjection::NotStarted => {
                    let (started, started_receiver) = oneshot::channel();
                    let signal = Arc::new(AtomicBool::new(false));
                    capture_thread = Some(spawn_capture_thread(
                        factory.clone(),
                        clock.clone(),
                        mailbox.clone(),
                        signal.clone(),
                        started,
                    ));
                    let initialized = started_receiver
                        .await
                        .expect("camera capture thread exited during initialization");
                    if initialized.is_err() {
                        let thread = capture_thread.take().expect("missing capture thread");
                        tokio::task::spawn_blocking(move || thread.join())
                            .await
                            .expect("camera capture join task failed")
                            .expect("camera capture thread panicked");
                        panic!("camera initialization failed");
                    }
                    stop_signal = Some(signal);
                    state = CameraActorProjection::Capturing;
                    projection
                        .send(state)
                        .expect("camera projection receivers closed unexpectedly");
                    respond
                        .send(StartCameraResponse::CameraCapturing)
                        .expect("StartCamera requester dropped response");
                }
                CameraActorProjection::Stopped => respond
                    .send(StartCameraResponse::CameraStartRejected(
                        CameraStartRejectReason::RestartNotSupported,
                    ))
                    .expect("StartCamera requester dropped response"),
                CameraActorProjection::Capturing | CameraActorProjection::Stopping => {
                    panic!("StartCamera received while camera active")
                }
            },
            ActorMessage::Stop(respond) => match state {
                CameraActorProjection::NotStarted => respond
                    .send(StopCameraResponse::CameraWasNotStarted)
                    .expect("StopCamera requester dropped response"),
                CameraActorProjection::Capturing => {
                    state = CameraActorProjection::Stopping;
                    projection
                        .send(state)
                        .expect("camera projection receivers closed unexpectedly");
                    stop_waiters.push(respond);
                    stop_signal
                        .as_ref()
                        .expect("capturing camera has no stop signal")
                        .store(true, Ordering::Release);
                }
                CameraActorProjection::Stopping => stop_waiters.push(respond),
                CameraActorProjection::Stopped => respond
                    .send(StopCameraResponse::CameraStopped)
                    .expect("StopCamera requester dropped response"),
            },
            ActorMessage::Captured(captured, processed) => {
                if state == CameraActorProjection::Capturing {
                    let image = Rgb8Image::try_from_packed_bytes(
                        captured.width,
                        captured.height,
                        captured.pixels,
                    )
                    .expect("camera adapter produced a non-canonical RGB8 image");
                    let frame = Arc::new(Frame::new(frame_ids.next(), captured.captured_at, image));
                    writer.publish(frame);
                }
                processed
                    .send(())
                    .expect("camera capture thread dropped processing handshake");
            }
            ActorMessage::CaptureThreadFinished(success) => {
                let thread = capture_thread
                    .take()
                    .expect("camera capture thread completed more than once");
                tokio::task::spawn_blocking(move || thread.join())
                    .await
                    .expect("camera capture join task failed")
                    .expect("camera capture thread panicked");
                assert!(success, "camera capture thread failed");
                assert_eq!(
                    state,
                    CameraActorProjection::Stopping,
                    "camera capture thread exited unexpectedly"
                );
                state = CameraActorProjection::Stopped;
                projection
                    .send(state)
                    .expect("camera projection receivers closed unexpectedly");
                for waiter in stop_waiters.drain(..) {
                    waiter
                        .send(StopCameraResponse::CameraStopped)
                        .expect("StopCamera requester dropped response");
                }
            }
            ActorMessage::Finish(respond) => {
                assert_eq!(
                    state,
                    CameraActorProjection::Stopped,
                    "camera actor communication release requires Stopped"
                );
                respond
                    .send(())
                    .expect("camera shutdown owner dropped release response");
                return;
            }
        }
    }
    panic!("camera actor mailbox closed unexpectedly");
}

fn spawn_capture_thread(
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    mailbox: mpsc::Sender<ActorMessage>,
    stop: Arc<AtomicBool>,
    started: oneshot::Sender<Result<(), ()>>,
) -> ThreadJoinHandle<()> {
    std::thread::Builder::new()
        .name(CAPTURE_THREAD_NAME.into())
        .spawn(move || {
            let mut initialization_failed = false;
            let result = catch_unwind(AssertUnwindSafe(|| {
                let mut device = match factory.start() {
                    Ok(device) => device,
                    Err(_) => {
                        initialization_failed = true;
                        started
                            .send(Err(()))
                            .expect("camera actor dropped start boundary");
                        panic!("camera initialization failed");
                    }
                };
                started
                    .send(Ok(()))
                    .expect("camera actor dropped start boundary");
                loop {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let captured = device
                        .capture(clock.as_ref())
                        .expect("camera capture failed");
                    let (processed, processing) = oneshot::channel();
                    mailbox
                        .blocking_send(ActorMessage::Captured(captured, processed))
                        .expect("camera actor mailbox closed during capture delivery");
                    processing
                        .blocking_recv()
                        .expect("camera actor dropped capture processing handshake");
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                }
                device.close().expect("camera close failed");
            }));
            if !initialization_failed {
                mailbox
                    .blocking_send(ActorMessage::CaptureThreadFinished(result.is_ok()))
                    .expect("camera actor mailbox closed during completion delivery");
            }
        })
        .expect("failed to spawn camera capture thread")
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

    mod stop {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn covers_all_states_and_attaches_waiters_until_close_and_join() {
            let barrier = FakeBarrier::new();
            let (actor, reader, receipts, _) = spawn_test_actor(
                [
                    image(vec![1, 2, 3]),
                    FakeCaptureStep::Block(barrier.clone()),
                    image(vec![4, 5, 6]),
                ],
                vec![
                    UtcTimestamp::new(1, 0).unwrap(),
                    UtcTimestamp::new(2, 0).unwrap(),
                ],
            );
            assert_eq!(
                actor.client.stop().await,
                StopCameraResponse::CameraWasNotStarted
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
                FakeReceipt::Blocking,
            ] {
                assert_eq!(receipts.recv().unwrap(), expected);
            }
            while reader.latest().is_none() {
                tokio::task::yield_now().await;
            }
            let retained = reader.latest().unwrap();
            let first = tokio::spawn({
                let client = actor.client.clone();
                async move { client.stop().await }
            });
            let mut projection = actor.client.projection();
            while *projection.borrow_and_update() != CameraActorProjection::Stopping {
                projection.changed().await.unwrap();
            }
            let second = tokio::spawn({
                let client = actor.client.clone();
                async move { client.stop().await }
            });
            assert!(!first.is_finished());
            assert!(!second.is_finished());

            barrier.release();
            for expected in [
                FakeReceipt::Released,
                FakeReceipt::ImageAcquired,
                FakeReceipt::ClockRead,
                FakeReceipt::Converted,
                FakeReceipt::Closed,
            ] {
                assert_eq!(receipts.recv().unwrap(), expected);
            }
            assert_eq!(first.await.unwrap(), StopCameraResponse::CameraStopped);
            assert_eq!(second.await.unwrap(), StopCameraResponse::CameraStopped);
            assert_eq!(*projection.borrow(), CameraActorProjection::Stopped);
            assert_eq!(reader.latest().unwrap().frame_id(), retained.frame_id());
            assert_eq!(retained.image().pixels(), &[1, 2, 3]);
            assert_eq!(actor.client.stop().await, StopCameraResponse::CameraStopped);
            assert_eq!(
                actor.client.start().await,
                StartCameraResponse::CameraStartRejected(
                    CameraStartRejectReason::RestartNotSupported
                )
            );

            actor.shutdown.finish(actor.completion).await;
        }
    }

    mod failures {
        use super::*;

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn capture_failure_is_fatal_and_does_not_publish() {
            let (actor, reader, receipts, _) = spawn_test_actor([FakeCaptureStep::Fail], vec![]);
            assert_eq!(
                actor.client.start().await,
                StartCameraResponse::CameraCapturing
            );
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::CaptureFailed);
            assert!(actor.completion.await.unwrap_err().is_panic());
            assert!(reader.latest().is_none());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn initialization_failure_is_fatal_without_state_or_frame_publication() {
            let (factory, _receipts) = FakeCameraFactory::failing_initialization();
            let (writer, reader) = latest_frame_store();
            let actor = spawn_camera_actor(
                writer,
                Arc::new(factory),
                Arc::new(ScriptClock::new(vec![])),
                FrameIdGenerator::new(),
            );
            let projection = actor.client.projection();
            let start = tokio::spawn({
                let client = actor.client.clone();
                async move { client.start().await }
            });

            assert!(actor.completion.await.unwrap_err().is_panic());
            assert!(start.await.unwrap_err().is_panic());
            assert_eq!(*projection.borrow(), CameraActorProjection::NotStarted);
            assert!(reader.latest().is_none());
        }

        struct BlockedInitializationFailure {
            entered: std::sync::mpsc::Sender<()>,
            release: Mutex<std::sync::mpsc::Receiver<()>>,
        }

        impl CameraDeviceFactory for BlockedInitializationFailure {
            fn start(
                &self,
            ) -> Result<
                Box<dyn crate::camera::adapter::CameraDevice>,
                crate::camera::adapter::CameraAdapterError,
            > {
                self.entered.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
                Err(crate::camera::adapter::CameraAdapterError::InitializationFailed)
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn initialization_failure_panics_when_control_messages_fill_mailbox() {
            let (entered, initialization_entered) = std::sync::mpsc::channel();
            let (release_initialization, release) = std::sync::mpsc::channel();
            let factory = BlockedInitializationFailure {
                entered,
                release: Mutex::new(release),
            };
            let (writer, _) = latest_frame_store();
            let actor = spawn_camera_actor(
                writer,
                Arc::new(factory),
                Arc::new(ScriptClock::new(vec![])),
                FrameIdGenerator::new(),
            );
            let start = tokio::spawn({
                let client = actor.client.clone();
                async move { client.start().await }
            });

            initialization_entered.recv().unwrap();
            let mut stop_responses = Vec::new();
            for _ in 0..MAILBOX_CAPACITY {
                let (respond, response) = oneshot::channel();
                actor
                    .client
                    .mailbox
                    .try_send(ActorMessage::Stop(respond))
                    .expect("actor must not drain controls while initialization is blocked");
                stop_responses.push(response);
            }
            release_initialization.send(()).unwrap();

            let completion =
                tokio::time::timeout(std::time::Duration::from_secs(1), actor.completion)
                    .await
                    .expect("initialization failure deadlocked with the full actor mailbox");
            assert!(completion.unwrap_err().is_panic());
            assert!(start.await.unwrap_err().is_panic());
            for response in stop_responses {
                assert!(response.await.is_err());
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn clock_and_conversion_failures_are_fatal_without_partial_frames() {
            for (step, times) in [
                (image(vec![1, 2, 3]), vec![]),
                (
                    FakeCaptureStep::Image(FakeSourceImage {
                        width: 1,
                        height: 1,
                        stride: 3,
                        format: FakePixelFormat::Rgb8,
                        bytes: vec![1, 2],
                    }),
                    vec![UtcTimestamp::new(1, 0).unwrap()],
                ),
            ] {
                let (actor, reader, _receipts, _) = spawn_test_actor([step], times);
                assert_eq!(
                    actor.client.start().await,
                    StartCameraResponse::CameraCapturing
                );
                assert!(actor.completion.await.unwrap_err().is_panic());
                assert!(reader.latest().is_none());
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn capture_thread_panic_is_supervised_and_does_not_publish() {
            let (actor, reader, _receipts, _) = spawn_test_actor([FakeCaptureStep::Panic], vec![]);
            assert_eq!(
                actor.client.start().await,
                StartCameraResponse::CameraCapturing
            );
            assert!(actor.completion.await.unwrap_err().is_panic());
            assert!(reader.latest().is_none());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn close_failure_never_publishes_stopped_or_completes_stop() {
            let barrier = FakeBarrier::new();
            let (factory, receipts) = FakeCameraFactory::scripted(
                [
                    FakeCaptureStep::Block(barrier.clone()),
                    image(vec![1, 2, 3]),
                ],
                true,
            );
            let (writer, _) = latest_frame_store();
            let actor = spawn_camera_actor(
                writer,
                Arc::new(factory),
                Arc::new(ScriptClock::new(vec![UtcTimestamp::new(1, 0).unwrap()])),
                FrameIdGenerator::new(),
            );
            assert_eq!(
                actor.client.start().await,
                StartCameraResponse::CameraCapturing
            );
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Blocking);
            let mut projection = actor.client.projection();
            let stop = tokio::spawn({
                let client = actor.client.clone();
                async move { client.stop().await }
            });
            projection.changed().await.unwrap();
            barrier.release();
            for expected in [
                FakeReceipt::Released,
                FakeReceipt::ImageAcquired,
                FakeReceipt::ClockRead,
                FakeReceipt::Converted,
                FakeReceipt::CloseFailed,
            ] {
                assert_eq!(receipts.recv().unwrap(), expected);
            }
            assert!(actor.completion.await.unwrap_err().is_panic());
            assert!(stop.await.unwrap_err().is_panic());
            assert_eq!(*projection.borrow(), CameraActorProjection::Stopping);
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

        #[test]
        fn capture_thread_waits_for_actor_processing_before_next_capture() {
            let (factory, receipts) =
                FakeCameraFactory::scripted([image(vec![1, 2, 3]), image(vec![4, 5, 6])], false);
            let clock = Arc::new(ScriptClock::new(vec![
                UtcTimestamp::new(1, 0).unwrap(),
                UtcTimestamp::new(2, 0).unwrap(),
            ]));
            let (mailbox, mut receiver) = mpsc::channel(MAILBOX_CAPACITY);
            let stop = Arc::new(AtomicBool::new(false));
            let (started, start_result) = oneshot::channel();
            let thread =
                spawn_capture_thread(Arc::new(factory), clock, mailbox, stop.clone(), started);
            assert_eq!(start_result.blocking_recv().unwrap(), Ok(()));
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Started);
            let processed = match receiver.blocking_recv().unwrap() {
                ActorMessage::Captured(captured, processed) => {
                    assert_eq!(captured.pixels, [1, 2, 3]);
                    processed
                }
                _ => panic!("expected first captured image"),
            };
            for expected in [
                FakeReceipt::ImageAcquired,
                FakeReceipt::ClockRead,
                FakeReceipt::Converted,
            ] {
                assert_eq!(receipts.recv().unwrap(), expected);
            }
            assert!(matches!(
                receipts.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            ));

            stop.store(true, Ordering::Release);
            processed.send(()).unwrap();
            assert_eq!(receipts.recv().unwrap(), FakeReceipt::Closed);
            assert!(matches!(
                receiver.blocking_recv().unwrap(),
                ActorMessage::CaptureThreadFinished(true)
            ));
            thread.join().unwrap();
        }
    }
}
