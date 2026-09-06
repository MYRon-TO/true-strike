//! Serialized ownership boundary for Inspection Actor state and submissions.
#![allow(
    dead_code,
    reason = "the production Actor composition is consumed by the later App Controller stage"
)]

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    config::{INSPECTION_CANCELLATION_GRACE_PERIOD, INSPECTION_EXECUTION_TIMEOUT},
    domain::{
        id::InspectionIdGenerator,
        time::{DeadlineTimer, MonotonicClock, UtcClock},
    },
    execution_contracts::CancellationTrigger,
    inspection::{
        message::{
            CancelCurrentForShutdown, CancelCurrentForShutdownResponse, CancelInspectionForSession,
            CancellationDeadlineElapsed, CancellationReason, ExecuteInspection,
            ExecutionDeadlineElapsed, InspectionActorClosed, InspectionActorProjection,
            InspectionEvent, InspectionMetadata, SubmitInspection, SubmitInspectionResponse,
            TerminatedTask, WorkerOutcome,
        },
        presentation::{
            InspectionPresentation, InspectionPresentationOutcome, PresentationStageIdentity,
        },
        worker::{InspectionWorker, WorkerOutputEnvelope},
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InspectionActorLifecycle {
    Active,
    Closing,
    Closed,
}

#[allow(
    dead_code,
    reason = "the approved state context retains timing and Plan ownership even when transitions need only their guards"
)]
pub struct RunningContext {
    metadata: InspectionMetadata,
    execution_started: crate::domain::time::MonotonicInstant,
    execution_deadline: crate::domain::time::MonotonicInstant,
    cancellation: CancellationTrigger,
    frame: Arc<crate::domain::frame::Frame>,
    plan: Arc<crate::inspection_plan::InspectionPlan>,
    execution_timer: JoinHandle<()>,
}

#[allow(
    dead_code,
    reason = "the approved cancellation context retains its immutable deadline"
)]
pub struct CancellingContext {
    running: RunningContext,
    fixed_reason: crate::inspection::message::CancellationReason,
    cancellation_deadline: crate::domain::time::MonotonicInstant,
    cancellation_timer: JoinHandle<()>,
    shutdown_waiters:
        Vec<oneshot::Sender<crate::inspection::message::CancelCurrentForShutdownResponse>>,
}

pub enum InspectionTaskState {
    Idle,
    Running(RunningContext),
    Cancelling(CancellingContext),
}

impl InspectionTaskState {
    fn active_metadata(&self) -> Option<&InspectionMetadata> {
        match self {
            Self::Idle => None,
            Self::Running(context) => Some(&context.metadata),
            Self::Cancelling(context) => Some(&context.running.metadata),
        }
    }

    fn projection(&self) -> InspectionActorProjection {
        match self {
            Self::Idle => InspectionActorProjection::Idle,
            Self::Running(context) => InspectionActorProjection::Running(context.metadata.clone()),
            Self::Cancelling(context) => InspectionActorProjection::Cancelling(
                context.running.metadata.clone(),
                context.fixed_reason,
            ),
        }
    }
}

enum ActorMessage {
    Submit(SubmitInspection, oneshot::Sender<SubmitInspectionResponse>),
    CancelForSession(CancelInspectionForSession),
    CancelForShutdown(
        CancelCurrentForShutdown,
        oneshot::Sender<CancelCurrentForShutdownResponse>,
    ),
    ExecutionDeadline(ExecutionDeadlineElapsed),
    CancellationDeadline(CancellationDeadlineElapsed),
    WorkerOutput(WorkerOutputEnvelope),
    Close(oneshot::Sender<InspectionActorClosed>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ClientLifecycle {
    Active,
    Closing,
    Closed,
    Fatal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActorCloseCompletion {
    Pending,
    Closed,
    Fatal,
}

struct ClientCloseState {
    lifecycle: Mutex<ClientLifecycle>,
    completion: watch::Sender<ActorCloseCompletion>,
}

#[derive(Clone)]
pub struct InspectionActorClient {
    mailbox: mpsc::UnboundedSender<ActorMessage>,
    projection: watch::Receiver<InspectionActorProjection>,
    close_state: Arc<ClientCloseState>,
}

impl InspectionActorClient {
    fn send_active(&self, message: ActorMessage) {
        let lifecycle = self.close_state.lifecycle.lock().unwrap();
        assert_eq!(
            *lifecycle,
            ClientLifecycle::Active,
            "inspection actor does not accept operations while closing or closed"
        );
        self.mailbox
            .send(message)
            .expect("inspection actor mailbox unexpectedly closed");
    }

    pub async fn submit(&self, request: SubmitInspection) -> SubmitInspectionResponse {
        let (response_tx, response_rx) = oneshot::channel();
        self.send_active(ActorMessage::Submit(request, response_tx));
        response_rx
            .await
            .expect("inspection actor dropped a submit response")
    }

    pub fn cancel_for_session(&self, request: CancelInspectionForSession) {
        self.send_active(ActorMessage::CancelForSession(request));
    }

    pub async fn cancel_current_for_shutdown(
        &self,
        request: CancelCurrentForShutdown,
    ) -> CancelCurrentForShutdownResponse {
        let (response_tx, response_rx) = oneshot::channel();
        self.send_active(ActorMessage::CancelForShutdown(request, response_tx));
        response_rx
            .await
            .expect("inspection actor dropped a shutdown cancellation response")
    }

    pub fn projection(&self) -> watch::Receiver<InspectionActorProjection> {
        self.projection.clone()
    }

    /// Closes an idle Actor and waits until its driver and communication receivers have exited.
    pub async fn close(&self) -> InspectionActorClosed {
        {
            let mut completion = self.close_state.completion.subscribe();
            let response = {
                let mut lifecycle = self.close_state.lifecycle.lock().unwrap();
                match *lifecycle {
                    ClientLifecycle::Active => {
                        *lifecycle = ClientLifecycle::Closing;
                        let (response_tx, response_rx) = oneshot::channel();
                        self.mailbox
                            .send(ActorMessage::Close(response_tx))
                            .expect("inspection actor mailbox unexpectedly closed");
                        Some(response_rx)
                    }
                    ClientLifecycle::Closing => None,
                    ClientLifecycle::Closed => return InspectionActorClosed,
                    ClientLifecycle::Fatal => panic!("inspection actor driver failed during close"),
                }
            };
            if let Some(response) = response {
                return response
                    .await
                    .expect("inspection actor dropped a close response");
            }
            match *completion
                .wait_for(|completed| *completed != ActorCloseCompletion::Pending)
                .await
                .expect("inspection actor close completion sender dropped")
            {
                ActorCloseCompletion::Closed => InspectionActorClosed,
                ActorCloseCompletion::Fatal => {
                    panic!("inspection actor driver failed during close")
                }
                ActorCloseCompletion::Pending => unreachable!(),
            }
        }
    }

    pub(crate) fn deliver_worker_output(&self, envelope: WorkerOutputEnvelope) {
        self.send_active(ActorMessage::WorkerOutput(envelope));
    }
}

pub struct InspectionActorHandle {
    pub client: InspectionActorClient,
    pub(crate) driver: JoinHandle<()>,
    pub events: mpsc::UnboundedReceiver<InspectionEvent>,
}

impl InspectionActorHandle {
    pub async fn wait(self) {
        self.driver
            .await
            .expect("inspection actor driver panicked or was cancelled");
    }
}

trait WorkerSubmission: Send + Sync + 'static {
    fn submit(&self, task: ExecuteInspection);
}

impl WorkerSubmission for InspectionWorker {
    fn submit(&self, task: ExecuteInspection) {
        InspectionWorker::submit(self, task)
            .unwrap_or_else(|error| panic!("failed to submit accepted inspection: {error}"));
    }
}

mod actor_state;

use actor_state::ActorState;

pub(crate) fn spawn(
    utc_clock: Arc<dyn UtcClock>,
    time: Arc<dyn MonotonicClock>,
    timer: Arc<dyn DeadlineTimer>,
) -> (InspectionActorHandle, InspectionWorker) {
    let (mailbox, receiver) = mpsc::unbounded_channel();
    let worker_mailbox = mailbox.clone();
    let worker = InspectionWorker::spawn_with_sink(Arc::new(move |output| {
        worker_mailbox
            .send(ActorMessage::WorkerOutput(output))
            .expect("inspection actor mailbox unexpectedly closed while delivering worker output");
    }));
    let handle = spawn_with_worker_and_mailbox(
        Arc::new(worker.clone()),
        utc_clock,
        time,
        timer,
        INSPECTION_EXECUTION_TIMEOUT,
        INSPECTION_CANCELLATION_GRACE_PERIOD,
        mailbox,
        receiver,
    );
    (handle, worker)
}

fn spawn_with_worker(
    worker: Arc<dyn WorkerSubmission>,
    utc_clock: Arc<dyn UtcClock>,
    time: Arc<dyn MonotonicClock>,
    timer: Arc<dyn DeadlineTimer>,
    execution_timeout: Duration,
    cancellation_grace_period: Duration,
) -> InspectionActorHandle {
    let (mailbox, receiver) = mpsc::unbounded_channel();
    spawn_with_worker_and_mailbox(
        worker,
        utc_clock,
        time,
        timer,
        execution_timeout,
        cancellation_grace_period,
        mailbox,
        receiver,
    )
}

#[allow(clippy::too_many_arguments)]
fn spawn_with_worker_and_mailbox(
    worker: Arc<dyn WorkerSubmission>,
    utc_clock: Arc<dyn UtcClock>,
    time: Arc<dyn MonotonicClock>,
    timer: Arc<dyn DeadlineTimer>,
    execution_timeout: Duration,
    cancellation_grace_period: Duration,
    mailbox: mpsc::UnboundedSender<ActorMessage>,
    mut receiver: mpsc::UnboundedReceiver<ActorMessage>,
) -> InspectionActorHandle {
    let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
    let (events_tx, events) = mpsc::unbounded_channel();
    let close_state = Arc::new(ClientCloseState {
        lifecycle: Mutex::new(ClientLifecycle::Active),
        completion: watch::channel(ActorCloseCompletion::Pending).0,
    });
    let client = InspectionActorClient {
        mailbox: mailbox.clone(),
        projection: projection_rx,
        close_state: Arc::clone(&close_state),
    };
    let actor_driver = tokio::spawn(async move {
        let mut state = ActorState {
            lifecycle: InspectionActorLifecycle::Active,
            task: InspectionTaskState::Idle,
            ids: InspectionIdGenerator::new(),
            worker,
            utc_clock,
            monotonic_clock: time,
            timer,
            mailbox,
            projection: projection_tx,
            events: events_tx,
            execution_timeout,
            cancellation_grace_period,
        };
        loop {
            let Some(message) = receiver.recv().await else {
                panic!("inspection actor mailbox unexpectedly closed");
            };
            match message {
                ActorMessage::Submit(request, response) => response
                    .send(state.submit(request))
                    .unwrap_or_else(|_| panic!("submit response receiver unexpectedly closed")),
                ActorMessage::CancelForSession(message) => state.cancel_for_session(message),
                ActorMessage::CancelForShutdown(_, response) => {
                    state.cancel_for_shutdown(response);
                }
                ActorMessage::ExecutionDeadline(message) => state.execution_deadline(message),
                ActorMessage::CancellationDeadline(message) => state.cancellation_deadline(message),
                ActorMessage::WorkerOutput(envelope) => state.worker_output(envelope),
                ActorMessage::Close(response) => {
                    assert_eq!(state.lifecycle, InspectionActorLifecycle::Active);
                    assert!(
                        matches!(state.task, InspectionTaskState::Idle),
                        "inspection actor close requires an idle task"
                    );
                    state.lifecycle = InspectionActorLifecycle::Closing;
                    state.lifecycle = InspectionActorLifecycle::Closed;
                    break response;
                }
            }
        }
    });
    let driver = tokio::spawn(async move {
        let close_response = match actor_driver.await {
            Ok(response) => response,
            Err(error) => {
                {
                    let mut lifecycle = close_state.lifecycle.lock().unwrap();
                    *lifecycle = ClientLifecycle::Fatal;
                }
                close_state
                    .completion
                    .send_replace(ActorCloseCompletion::Fatal);
                panic!("inspection actor driver panicked or was cancelled: {error}");
            }
        };
        {
            let mut lifecycle = close_state.lifecycle.lock().unwrap();
            *lifecycle = ClientLifecycle::Closed;
        }
        close_state
            .completion
            .send_replace(ActorCloseCompletion::Closed);
        close_response
            .send(InspectionActorClosed)
            .unwrap_or_else(|_| panic!("inspection actor close response receiver dropped"));
    });
    InspectionActorHandle {
        client,
        driver,
        events,
    }
}

#[cfg(test)]
#[path = "actor_tests/state.rs"]
mod state;

#[cfg(test)]
#[path = "actor_tests/mod.rs"]
mod tests;
