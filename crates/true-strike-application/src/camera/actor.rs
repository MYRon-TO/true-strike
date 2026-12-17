//! Serialized Camera Actor and its dedicated blocking capture thread.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle as ThreadJoinHandle,
    time::{Duration, Instant},
};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    camera::{
        adapter::{CameraAdapterError, CameraDeviceFactory, CameraOpenError, CapturedImage},
        message::{
            CameraActorProjection, CameraStopReason, OpenCameraResponse, StopCameraResponse,
        },
    },
    domain::{
        frame::{Frame, Rgb8Image},
        id::{ChannelId, FrameIdGenerator},
        time::UtcClock,
    },
    frame_store::{LatestFrameReader, LatestFrameShutdown, LatestFrameWriter, latest_frame_store},
};

const MAILBOX_CAPACITY: usize = 2;
const CAPTURE_THREAD_NAME: &str = "camera-capture";

enum ActorMessage {
    Open(
        String,
        Option<ChannelId>,
        oneshot::Sender<OpenCameraResponse>,
    ),
    Stop(oneshot::Sender<StopCameraResponse>),
    Captured(CapturedImage, oneshot::Sender<()>),
    Interrupted(oneshot::Sender<()>),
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
    /// Opens the selected stable device ID for this one-shot session.
    pub async fn open(&self, device_id: String) -> OpenCameraResponse {
        self.open_for_channel(device_id, None).await
    }

    pub(crate) async fn open_for_channel(
        &self,
        device_id: String,
        channel: Option<ChannelId>,
    ) -> OpenCameraResponse {
        let (respond, response) = oneshot::channel();
        self.mailbox
            .send(ActorMessage::Open(device_id, channel, respond))
            .await
            .expect("camera actor mailbox closed unexpectedly");
        response.await.expect("camera actor dropped Open response")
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

/// One opening, including its unpublished frame position and reliable stop notice.
/// After a successful open, keep `stopping` until delivery. It is not a release
/// acknowledgement: use `client.stop()` to wait for close and join.
pub struct CameraSession {
    pub actor: CameraActor,
    pub frames: LatestFrameReader,
    pub stopping: oneshot::Receiver<CameraStopReason>,
}

#[must_use]
pub fn spawn_camera_session(
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    frame_ids: Arc<FrameIdGenerator>,
) -> CameraSession {
    let (writer, frames) = latest_frame_store();
    let (notify, stopping) = oneshot::channel();
    let actor = spawn_actor(writer, factory, clock, frame_ids, Some(notify));
    CameraSession {
        actor,
        frames,
        stopping,
    }
}

/// Single-store entry point for the existing Controller and verification tool.
#[must_use]
pub fn spawn_camera_actor(
    writer: LatestFrameWriter,
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    frame_ids: impl Into<Arc<FrameIdGenerator>>,
) -> CameraActor {
    spawn_actor(writer, factory, clock, frame_ids.into(), None)
}

fn spawn_actor(
    writer: LatestFrameWriter,
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    frame_ids: Arc<FrameIdGenerator>,
    notify: Option<oneshot::Sender<CameraStopReason>>,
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
        (writer, notify),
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
    (writer, mut notify): (LatestFrameWriter, Option<oneshot::Sender<CameraStopReason>>),
    factory: Arc<dyn CameraDeviceFactory>,
    clock: Arc<dyn UtcClock>,
    frame_ids: Arc<FrameIdGenerator>,
) {
    let mut state = CameraActorProjection::NotStarted;
    let mut stop_signal: Option<Arc<AtomicBool>> = None;
    let mut capture_thread: Option<ThreadJoinHandle<()>> = None;
    let mut stop_waiters = Vec::new();
    while let Some(message) = receiver.recv().await {
        match message {
            ActorMessage::Open(device_id, channel, respond) => match state {
                CameraActorProjection::NotStarted => {
                    let (started, started_receiver) = oneshot::channel();
                    let signal = Arc::new(AtomicBool::new(false));
                    capture_thread = Some(spawn_capture_thread(
                        factory.clone(),
                        device_id,
                        clock.clone(),
                        mailbox.clone(),
                        CaptureControl {
                            channel,
                            stop: signal.clone(),
                            frames: writer.shutdown(),
                            notify: notify.take(),
                        },
                        started,
                    ));
                    match started_receiver
                        .await
                        .expect("camera capture thread exited during initialization")
                    {
                        Ok(()) => {
                            stop_signal = Some(signal);
                            state = CameraActorProjection::Capturing;
                            projection
                                .send(state)
                                .expect("camera projection receivers closed unexpectedly");
                            respond
                                .send(OpenCameraResponse::CameraCapturing)
                                .expect("OpenCamera requester dropped response");
                        }
                        Err(error) => {
                            let thread = capture_thread.take().expect("missing capture thread");
                            tokio::task::spawn_blocking(move || thread.join())
                                .await
                                .expect("camera capture join task failed")
                                .expect("camera capture thread panicked");
                            respond
                                .send(OpenCameraResponse::CameraOpenFailed(error))
                                .expect("OpenCamera requester dropped response");
                            return;
                        }
                    }
                }
                CameraActorProjection::Capturing | CameraActorProjection::Stopping(_) => {
                    panic!("OpenCamera received while camera active")
                }
                CameraActorProjection::Stopped(_) => {
                    panic!("stopped camera actor cannot be reopened")
                }
            },
            ActorMessage::Stop(respond) => match state {
                CameraActorProjection::NotStarted => respond
                    .send(StopCameraResponse::CameraWasNotStarted)
                    .expect("StopCamera requester dropped response"),
                CameraActorProjection::Capturing => {
                    stop_signal
                        .as_ref()
                        .expect("capturing camera has no stop signal")
                        .store(true, Ordering::Release);
                    state = CameraActorProjection::Stopping(CameraStopReason::Requested);
                    projection
                        .send(state)
                        .expect("camera projection receivers closed unexpectedly");
                    stop_waiters.push(respond);
                }
                CameraActorProjection::Stopping(_) => stop_waiters.push(respond),
                CameraActorProjection::Stopped(_) => respond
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
            ActorMessage::Interrupted(processed) => {
                assert!(matches!(
                    state,
                    CameraActorProjection::Capturing | CameraActorProjection::Stopping(_)
                ));
                state = CameraActorProjection::Stopping(CameraStopReason::CaptureInterrupted);
                projection
                    .send(state)
                    .expect("camera projection receivers closed unexpectedly");
                processed
                    .send(())
                    .expect("camera thread dropped interruption handshake");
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
                let CameraActorProjection::Stopping(reason) = state else {
                    panic!("camera capture thread exited unexpectedly");
                };
                writer.shutdown().clear();
                state = CameraActorProjection::Stopped(reason);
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
                assert!(
                    matches!(state, CameraActorProjection::Stopped(_)),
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

struct CaptureControl {
    channel: Option<ChannelId>,
    stop: Arc<AtomicBool>,
    frames: LatestFrameShutdown,
    notify: Option<oneshot::Sender<CameraStopReason>>,
}

fn spawn_capture_thread(
    factory: Arc<dyn CameraDeviceFactory>,
    device_id: String,
    clock: Arc<dyn UtcClock>,
    mailbox: mpsc::Sender<ActorMessage>,
    control: CaptureControl,
    started: oneshot::Sender<Result<(), CameraOpenError>>,
) -> ThreadJoinHandle<()> {
    std::thread::Builder::new()
        .name(CAPTURE_THREAD_NAME.into())
        .spawn(move || {
            static NEXT_OPENING: AtomicU64 = AtomicU64::new(1);
            let _opening = tracing::info_span!("capture",
                opening = NEXT_OPENING.fetch_add(1, Ordering::Relaxed),
                channel = control.channel.as_ref().map(ChannelId::as_str),
                device = %device_id,
            )
            .entered();
            let mut initialization_failed = false;
            let result = catch_unwind(AssertUnwindSafe(|| {
                let opened = factory.open(&device_id);
                let mut device = match opened {
                    Ok(device) => device,
                    Err(error) => {
                        tracing::warn!(?error, "camera open failed");
                        initialization_failed = true;
                        started
                            .send(Err(error))
                            .expect("camera actor dropped start boundary");
                        return;
                    }
                };
                started
                    .send(Ok(()))
                    .expect("camera actor dropped start boundary");
                let start = Instant::now();
                let mut last_report = start;
                let mut frames = 0_u64;
                let reason = loop {
                    if control.stop.load(Ordering::Acquire) {
                        break CameraStopReason::Requested;
                    }
                    let captured = match device.capture(clock.as_ref()) {
                        Ok(image) => image,
                        Err(CameraAdapterError::CaptureFailed) => {
                            // The preceding publish handshake has completed. No frame
                            // can race this clear, even if the actor mailbox is full.
                            if control.notify.is_some() {
                                control.frames.interrupt();
                            } else {
                                // The legacy Controller still reuses its single store.
                                control.frames.clear();
                            }
                            break CameraStopReason::CaptureInterrupted;
                        }
                        Err(error) => panic!("camera capture failed: {error:?}"),
                    };
                    frames += 1;
                    let now = Instant::now();
                    if now.duration_since(last_report) >= Duration::from_secs(10) {
                        tracing::info!(
                            frames,
                            elapsed_ms = now.duration_since(start).as_millis(),
                            "capture progress"
                        );
                        last_report = now;
                    }
                    let (processed, processing) = oneshot::channel();
                    mailbox
                        .blocking_send(ActorMessage::Captured(captured, processed))
                        .expect("camera actor mailbox closed during capture delivery");
                    processing
                        .blocking_recv()
                        .expect("camera actor dropped capture processing handshake");
                };
                let elapsed_ms = start.elapsed().as_millis();
                if let Some(notify) = control.notify {
                    notify
                        .send(reason)
                        .expect("camera session dropped stop notice");
                }
                if reason == CameraStopReason::CaptureInterrupted {
                    let (processed, processing) = oneshot::channel();
                    mailbox
                        .blocking_send(ActorMessage::Interrupted(processed))
                        .expect("camera actor mailbox closed during interruption");
                    processing
                        .blocking_recv()
                        .expect("camera actor dropped interruption handshake");
                }
                device.close().expect("camera close failed");
                tracing::info!(frames, elapsed_ms, ?reason, "capture stopped");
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
