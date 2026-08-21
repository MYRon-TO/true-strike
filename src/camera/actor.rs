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
#[path = "actor_tests.rs"]
mod tests;
