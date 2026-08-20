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
    inspection::{
        cancellation::CancellationTrigger,
        message::{
            CancelCurrentForShutdown, CancelCurrentForShutdownResponse, CancelInspectionForSession,
            CancellationDeadlineElapsed, CancellationReason, ExecuteInspection,
            ExecutionDeadlineElapsed, InspectionActorClosed, InspectionActorProjection,
            InspectionEvent, InspectionMetadata, SubmitInspection, SubmitInspectionResponse,
            TerminatedTask, WorkerOutcome,
        },
        presentation::{InspectionPresentation, InspectionPresentationOutcome},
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
    plan: Arc<crate::scheme::plan::InspectionPlan>,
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

struct ActorState {
    lifecycle: InspectionActorLifecycle,
    task: InspectionTaskState,
    ids: InspectionIdGenerator,
    worker: Arc<dyn WorkerSubmission>,
    utc_clock: Arc<dyn UtcClock>,
    monotonic_clock: Arc<dyn MonotonicClock>,
    timer: Arc<dyn DeadlineTimer>,
    mailbox: mpsc::UnboundedSender<ActorMessage>,
    projection: watch::Sender<InspectionActorProjection>,
    events: mpsc::UnboundedSender<InspectionEvent>,
    execution_timeout: Duration,
    cancellation_grace_period: Duration,
}

impl ActorState {
    fn submit(&mut self, request: SubmitInspection) -> SubmitInspectionResponse {
        assert_eq!(self.lifecycle, InspectionActorLifecycle::Active);
        if let Some(metadata) = self.task.active_metadata() {
            return SubmitInspectionResponse::Busy(metadata.clone());
        }

        let inspection_id = self.ids.next();
        let started_at = self
            .utc_clock
            .now()
            .expect("UTC clock failed while accepting inspection");
        let metadata = InspectionMetadata::new(
            inspection_id,
            request.mode_session_id,
            request.inspection_kind,
            request.frame.frame_id(),
            request.plan.scheme_id().clone(),
            request.plan.revision(),
            started_at,
        );
        let (cancellation, observer) = CancellationTrigger::new();
        self.worker.submit(ExecuteInspection {
            metadata: metadata.clone(),
            frame: Arc::clone(&request.frame),
            plan: Arc::clone(&request.plan),
            cancellation: observer,
        });

        let execution_started = self.monotonic_clock.now();
        let execution_deadline = execution_started
            .checked_add(self.execution_timeout)
            .expect("inspection execution deadline overflowed");
        let mailbox = self.mailbox.clone();
        let wait = self.timer.wait_until(execution_deadline);
        let execution_timer = tokio::spawn(async move {
            wait.await;
            mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    inspection_id,
                )))
                .expect("inspection actor mailbox unexpectedly closed");
        });
        self.task = InspectionTaskState::Running(RunningContext {
            metadata: metadata.clone(),
            execution_started,
            execution_deadline,
            cancellation,
            frame: request.frame,
            plan: request.plan,
            execution_timer,
        });
        self.projection.send_replace(self.task.projection());
        SubmitInspectionResponse::Accepted(metadata)
    }

    fn begin_cancellation(
        &mut self,
        reason: CancellationReason,
        shutdown_waiter: Option<oneshot::Sender<CancelCurrentForShutdownResponse>>,
    ) {
        let state = std::mem::replace(&mut self.task, InspectionTaskState::Idle);
        let InspectionTaskState::Running(running) = state else {
            panic!("begin_cancellation requires a running inspection");
        };
        let cancellation_started = self.monotonic_clock.now();
        let cancellation_deadline = cancellation_started
            .checked_add(self.cancellation_grace_period)
            .expect("inspection cancellation deadline overflowed");
        running.cancellation.cancel();
        running.execution_timer.abort();
        let inspection_id = running.metadata.inspection_id();
        let mailbox = self.mailbox.clone();
        let wait = self.timer.wait_until(cancellation_deadline);
        let cancellation_timer = tokio::spawn(async move {
            wait.await;
            mailbox
                .send(ActorMessage::CancellationDeadline(
                    CancellationDeadlineElapsed(inspection_id),
                ))
                .expect("inspection actor mailbox unexpectedly closed");
        });
        self.task = InspectionTaskState::Cancelling(CancellingContext {
            running,
            fixed_reason: reason,
            cancellation_deadline,
            cancellation_timer,
            shutdown_waiters: shutdown_waiter.into_iter().collect(),
        });
        self.projection.send_replace(self.task.projection());
    }

    fn execution_deadline(&mut self, message: ExecutionDeadlineElapsed) {
        let matches = matches!(
            &self.task,
            InspectionTaskState::Running(context)
                if context.metadata.inspection_id() == message.0
        );
        if matches {
            self.begin_cancellation(CancellationReason::Timeout, None);
        }
    }

    fn cancel_for_session(&mut self, message: CancelInspectionForSession) {
        let matches = matches!(
            &self.task,
            InspectionTaskState::Running(context)
                if context.metadata.mode_session_id() == message.mode_session_id
        );
        if matches {
            self.begin_cancellation(CancellationReason::ReturnHome, None);
        }
    }

    fn cancel_for_shutdown(&mut self, response: oneshot::Sender<CancelCurrentForShutdownResponse>) {
        match &mut self.task {
            InspectionTaskState::Idle => response
                .send(CancelCurrentForShutdownResponse::InspectionBecameIdle(None))
                .unwrap_or_else(|_| panic!("shutdown cancellation response receiver dropped")),
            InspectionTaskState::Running(_) => {
                self.begin_cancellation(CancellationReason::Shutdown, Some(response));
            }
            InspectionTaskState::Cancelling(context) => context.shutdown_waiters.push(response),
        }
    }

    fn cancellation_deadline(&self, message: CancellationDeadlineElapsed) {
        if matches!(
            &self.task,
            InspectionTaskState::Cancelling(context)
                if context.running.metadata.inspection_id() == message.0
        ) {
            panic!("inspection worker exceeded cancellation grace period");
        }
    }

    fn worker_output(&mut self, envelope: WorkerOutputEnvelope) {
        let WorkerOutputEnvelope { outcome, receipt } = envelope;
        let outcome_id = match &outcome {
            WorkerOutcome::Completed(id, _)
            | WorkerOutcome::Failed(id, _)
            | WorkerOutcome::Cancelled(id) => *id,
        };
        let state = std::mem::replace(&mut self.task, InspectionTaskState::Idle);
        match state {
            InspectionTaskState::Idle => {}
            InspectionTaskState::Running(context)
                if context.metadata.inspection_id() != outcome_id =>
            {
                self.task = InspectionTaskState::Running(context);
            }
            InspectionTaskState::Running(context) => {
                let event = match outcome {
                    WorkerOutcome::Completed(_, result) => InspectionEvent::InspectionCompleted {
                        presentation: InspectionPresentation::new(
                            context.metadata.clone(),
                            Arc::clone(&context.frame),
                            InspectionPresentationOutcome::Completed(result),
                        ),
                    },
                    WorkerOutcome::Failed(_, error) => InspectionEvent::InspectionFailed {
                        presentation: InspectionPresentation::new(
                            context.metadata.clone(),
                            Arc::clone(&context.frame),
                            InspectionPresentationOutcome::Failed(error),
                        ),
                    },
                    WorkerOutcome::Cancelled(_) => {
                        panic!("running inspection produced a cancelled worker outcome")
                    }
                };
                context.execution_timer.abort();
                drop(context);
                self.projection
                    .send_replace(InspectionActorProjection::Idle);
                self.events
                    .send(event)
                    .expect("inspection event receiver unexpectedly closed");
            }
            InspectionTaskState::Cancelling(context)
                if context.running.metadata.inspection_id() != outcome_id =>
            {
                self.task = InspectionTaskState::Cancelling(context);
            }
            InspectionTaskState::Cancelling(context) => {
                let inspection_id = context.running.metadata.inspection_id();
                let metadata = context.running.metadata.clone();
                let fixed_reason = context.fixed_reason;
                let waiters = context.shutdown_waiters;
                context.running.execution_timer.abort();
                context.cancellation_timer.abort();
                drop(context.running);
                self.projection
                    .send_replace(InspectionActorProjection::Idle);
                for waiter in waiters {
                    waiter
                        .send(CancelCurrentForShutdownResponse::InspectionBecameIdle(
                            Some(TerminatedTask {
                                inspection_id,
                                fixed_cancellation_reason: fixed_reason,
                            }),
                        ))
                        .unwrap_or_else(|_| {
                            panic!("shutdown cancellation response receiver dropped")
                        });
                }
                if fixed_reason == CancellationReason::Timeout {
                    self.events
                        .send(InspectionEvent::InspectionTimedOut { metadata })
                        .expect("inspection event receiver unexpectedly closed");
                }
            }
        }
        receipt
            .acknowledge()
            .unwrap_or_else(|error| panic!("failed to acknowledge worker outcome: {error}"));
    }
}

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
mod state {
    use super::*;

    #[test]
    fn projections_copy_only_committed_protocol_values() {
        assert_eq!(
            InspectionTaskState::Idle.projection(),
            InspectionActorProjection::Idle
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use crate::{
        domain::{
            frame::{Frame, Rgb8Image},
            id::{FrameIdGenerator, ModeSessionIdGenerator, SchemeId},
            time::{ManualTimeDriver, UtcClockError, UtcTimestamp},
        },
        inspection::{
            message::InspectionKind,
            result::{
                InspectionCoreOutcome, InspectionCoreOutput, InspectionDecision, Visualization,
            },
        },
        scheme::{
            model::{DecisionRule, InspectionSchemeConfig},
            plan::build_inspection_plan,
            registry::OperatorRegistry,
        },
    };

    struct FixedUtc(UtcTimestamp);
    impl UtcClock for FixedUtc {
        fn now(&self) -> Result<UtcTimestamp, UtcClockError> {
            Ok(self.0)
        }
    }

    #[derive(Default)]
    struct MockWorker(Mutex<Vec<ExecuteInspection>>);
    impl WorkerSubmission for MockWorker {
        fn submit(&self, task: ExecuteInspection) {
            self.0.lock().unwrap().push(task);
        }
    }

    fn request(session: crate::domain::id::ModeSessionId) -> SubmitInspection {
        request_with_rule(session, DecisionRule::AlwaysPass)
    }

    fn request_with_rule(
        session: crate::domain::id::ModeSessionId,
        decision_rule: DecisionRule,
    ) -> SubmitInspection {
        let frame = Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
        ));
        let config = InspectionSchemeConfig {
            scheme_id: SchemeId::new("actor_test").unwrap(),
            revision: 9,
            name: "Actor test".into(),
            stages: vec![],
            decision_rule,
        };
        let plan = Arc::new(
            build_inspection_plan(
                &config,
                &OperatorRegistry::new(vec![], Duration::from_secs(10)),
            )
            .unwrap(),
        );
        SubmitInspection {
            mode_session_id: session,
            inspection_kind: InspectionKind::Test,
            frame,
            plan,
        }
    }

    mod submit {
        use super::*;

        #[tokio::test]
        async fn accepted_commits_running_before_response_and_busy_has_no_worker_side_effect() {
            let worker = Arc::new(MockWorker::default());
            let time = Arc::new(ManualTimeDriver::new());
            let handle = spawn_with_worker(
                worker.clone(),
                Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
                time.clone(),
                time,
                Duration::from_secs(30),
                Duration::from_secs(10),
            );
            let session = ModeSessionIdGenerator::new().next();
            let accepted = handle.client.submit(request(session)).await;
            let metadata = match accepted {
                SubmitInspectionResponse::Accepted(value) => value,
                other => panic!("unexpected response: {other:?}"),
            };
            assert_eq!(metadata.inspection_id().get(), 1);
            assert_eq!(metadata.started_at(), UtcTimestamp::new(42, 7).unwrap());
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(metadata.clone())
            );
            assert_eq!(worker.0.lock().unwrap().len(), 1);

            let rejected = request(session);
            let frame = Arc::downgrade(&rejected.frame);
            assert_eq!(
                handle.client.submit(rejected).await,
                SubmitInspectionResponse::Busy(metadata)
            );
            assert_eq!(worker.0.lock().unwrap().len(), 1);
            assert!(frame.upgrade().is_none());
            handle.driver.abort();
        }
    }

    fn test_actor(
        execution_timeout: Duration,
        cancellation_grace_period: Duration,
    ) -> (
        InspectionActorHandle,
        Arc<MockWorker>,
        Arc<ManualTimeDriver>,
    ) {
        let worker = Arc::new(MockWorker::default());
        let time = Arc::new(ManualTimeDriver::new());
        let handle = spawn_with_worker(
            worker.clone(),
            Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
            time.clone(),
            time.clone(),
            execution_timeout,
            cancellation_grace_period,
        );
        (handle, worker, time)
    }

    async fn yield_until_projection(
        client: &InspectionActorClient,
        expected: &InspectionActorProjection,
    ) {
        for _ in 0..20 {
            if &*client.projection().borrow() == expected {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("actor did not publish expected projection: {expected:?}");
    }

    mod timers {
        use super::*;

        #[tokio::test]
        async fn execution_timer_never_fires_early_and_timeout_starts_cancellation() {
            let (handle, worker, time) =
                test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let session = ModeSessionIdGenerator::new().next();
            let metadata = match handle.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(value) => value,
                other => panic!("unexpected response: {other:?}"),
            };

            time.advance(Duration::from_secs(29));
            tokio::task::yield_now().await;
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(metadata.clone())
            );
            time.advance(Duration::from_secs(1));
            let expected =
                InspectionActorProjection::Cancelling(metadata, CancellationReason::Timeout);
            yield_until_projection(&handle.client, &expected).await;
            assert!(worker.0.lock().unwrap()[0].cancellation.is_cancelled());
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            let shutdown = tokio::spawn({
                let client = handle.client.clone();
                async move {
                    client
                        .cancel_current_for_shutdown(CancelCurrentForShutdown)
                        .await
                }
            });
            tokio::task::yield_now().await;
            assert_eq!(*handle.client.projection().borrow(), expected);
            assert!(!shutdown.is_finished());
            shutdown.abort();
            handle.driver.abort();
        }

        #[tokio::test]
        async fn cancellation_deadline_is_measured_from_first_cancellation() {
            let (handle, _, time) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let session = ModeSessionIdGenerator::new().next();
            let metadata = match handle.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(value) => value,
                other => panic!("unexpected response: {other:?}"),
            };
            time.advance(Duration::from_secs(4));
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            let expected =
                InspectionActorProjection::Cancelling(metadata, CancellationReason::ReturnHome);
            yield_until_projection(&handle.client, &expected).await;
            time.advance(Duration::from_secs(9));
            tokio::task::yield_now().await;
            assert!(!handle.driver.is_finished());
            time.advance(Duration::from_secs(1));
            for _ in 0..20 {
                if handle.driver.is_finished() {
                    break;
                }
                tokio::task::yield_now().await;
            }
            assert!(handle.driver.await.is_err());
        }
    }

    mod cancellation {
        use super::*;

        #[tokio::test]
        async fn return_home_matches_session_and_first_reason_remains_fixed() {
            let (handle, _, time) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let sessions = ModeSessionIdGenerator::new();
            let session = sessions.next();
            let other_session = sessions.next();
            let metadata = match handle.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(value) => value,
                other => panic!("unexpected response: {other:?}"),
            };
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: other_session,
                });
            tokio::task::yield_now().await;
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(metadata.clone())
            );
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            let expected =
                InspectionActorProjection::Cancelling(metadata, CancellationReason::ReturnHome);
            yield_until_projection(&handle.client, &expected).await;
            time.advance(Duration::from_secs(5));
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            let shutdown = tokio::spawn({
                let client = handle.client.clone();
                async move {
                    client
                        .cancel_current_for_shutdown(CancelCurrentForShutdown)
                        .await
                }
            });
            tokio::task::yield_now().await;
            assert_eq!(*handle.client.projection().borrow(), expected);
            assert!(!shutdown.is_finished());
            shutdown.abort();
            handle.driver.abort();
        }

        #[tokio::test]
        async fn shutdown_is_immediate_when_idle_and_is_first_reason_when_running() {
            let (idle, _, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            assert_eq!(
                idle.client
                    .cancel_current_for_shutdown(CancelCurrentForShutdown)
                    .await,
                CancelCurrentForShutdownResponse::InspectionBecameIdle(None)
            );
            idle.driver.abort();

            let (running, _, time) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let session = ModeSessionIdGenerator::new().next();
            let metadata = match running.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(value) => value,
                other => panic!("unexpected response: {other:?}"),
            };
            let waiter = tokio::spawn({
                let client = running.client.clone();
                async move {
                    client
                        .cancel_current_for_shutdown(CancelCurrentForShutdown)
                        .await
                }
            });
            let expected =
                InspectionActorProjection::Cancelling(metadata, CancellationReason::Shutdown);
            yield_until_projection(&running.client, &expected).await;
            time.advance(Duration::from_secs(1));
            running
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            tokio::task::yield_now().await;
            assert_eq!(*running.client.projection().borrow(), expected);
            assert!(!waiter.is_finished());
            waiter.abort();
            running.driver.abort();
        }
    }

    mod outcomes {
        use super::*;
        use crate::inspection::{
            result::{
                DecisionRuleKind, InspectionCoreOutcome, InspectionCoreOutput, InspectionDecision,
                InspectionError, Visualization,
            },
            worker::InspectionWorker,
        };

        fn completed() -> InspectionCoreOutcome {
            InspectionCoreOutcome::Completed(InspectionCoreOutput {
                decision: InspectionDecision::Pass,
                measurements: vec![],
                defects: vec![],
                visualization: Visualization::None,
            })
        }

        fn failed() -> InspectionCoreOutcome {
            InspectionCoreOutcome::Failed(InspectionError::DecisionEvaluationFailed {
                decision_rule_kind: DecisionRuleKind::AlwaysPass,
                code: "decision_rule.evaluation.failed".into(),
                diagnostic: "controlled failure".into(),
            })
        }

        pub(super) fn actor_with_outcome(
            outcome: InspectionCoreOutcome,
        ) -> (
            InspectionActorHandle,
            mpsc::UnboundedReceiver<WorkerOutputEnvelope>,
        ) {
            let (output_tx, output_rx) = mpsc::unbounded_channel();
            let worker = Arc::new(InspectionWorker::spawn_with_runner(
                output_tx,
                Arc::new(move |_| outcome.clone()),
            ));
            let time = Arc::new(ManualTimeDriver::new());
            let handle = spawn_with_worker(
                worker,
                Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
                time.clone(),
                time,
                Duration::from_secs(30),
                Duration::from_secs(10),
            );
            (handle, output_rx)
        }

        #[tokio::test]
        async fn running_completed_and_failed_publish_presentation_after_idle() {
            for (outcome, completed_expected) in [(completed(), true), (failed(), false)] {
                let (mut handle, mut outputs) = actor_with_outcome(outcome);
                let metadata = match handle
                    .client
                    .submit(request(ModeSessionIdGenerator::new().next()))
                    .await
                {
                    SubmitInspectionResponse::Accepted(metadata) => metadata,
                    other => panic!("unexpected response: {other:?}"),
                };
                handle
                    .client
                    .deliver_worker_output(outputs.recv().await.unwrap());
                let event = handle.events.recv().await.unwrap();
                assert_eq!(
                    *handle.client.projection().borrow(),
                    InspectionActorProjection::Idle
                );
                match event {
                    InspectionEvent::InspectionCompleted { presentation } if completed_expected => {
                        assert_eq!(presentation.metadata(), &metadata);
                        assert_eq!(presentation.frame().frame_id(), metadata.frame_id());
                    }
                    InspectionEvent::InspectionFailed { presentation } if !completed_expected => {
                        assert_eq!(presentation.metadata(), &metadata);
                        assert_eq!(presentation.frame().frame_id(), metadata.frame_id());
                    }
                    other => panic!("unexpected event: {other:?}"),
                }
                handle.driver.abort();
            }
        }

        #[tokio::test]
        async fn cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout() {
            for outcome in [completed(), failed(), InspectionCoreOutcome::Cancelled] {
                let (mut handle, mut outputs) = actor_with_outcome(outcome);
                let metadata = match handle
                    .client
                    .submit(request(ModeSessionIdGenerator::new().next()))
                    .await
                {
                    SubmitInspectionResponse::Accepted(metadata) => metadata,
                    other => panic!("unexpected response: {other:?}"),
                };
                handle
                    .client
                    .mailbox
                    .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                        metadata.inspection_id(),
                    )))
                    .unwrap();
                let expected = InspectionActorProjection::Cancelling(
                    metadata.clone(),
                    CancellationReason::Timeout,
                );
                yield_until_projection(&handle.client, &expected).await;
                handle
                    .client
                    .deliver_worker_output(outputs.recv().await.unwrap());
                let event = handle.events.recv().await.unwrap();
                assert_eq!(event, InspectionEvent::InspectionTimedOut { metadata });
                assert_eq!(
                    *handle.client.projection().borrow(),
                    InspectionActorProjection::Idle
                );
                assert!(handle.events.try_recv().is_err());
                handle.driver.abort();
            }
        }

        #[tokio::test]
        async fn mailbox_order_deterministically_arbitrates_outcome_and_deadlines() {
            // Outcome first: receiving the event is the processing barrier. A deadline
            // injected afterwards is stale and cannot change the committed Idle state.
            let (mut completed_handle, mut completed_outputs) = actor_with_outcome(completed());
            let completed_metadata = match completed_handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            completed_handle
                .client
                .deliver_worker_output(completed_outputs.recv().await.unwrap());
            assert!(matches!(
                completed_handle.events.recv().await,
                Some(InspectionEvent::InspectionCompleted { .. })
            ));
            completed_handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    completed_metadata.inspection_id(),
                )))
                .unwrap();
            let next = request(ModeSessionIdGenerator::new().next());
            assert!(matches!(
                completed_handle.client.submit(next).await,
                SubmitInspectionResponse::Accepted(_)
            ));
            assert!(completed_handle.events.try_recv().is_err());
            completed_handle.driver.abort();

            // Execution deadline first: projection observation is the processing
            // barrier, so a later Completed outcome is discarded as cancellation.
            let (mut timeout_handle, mut timeout_outputs) = actor_with_outcome(completed());
            let timeout_metadata = match timeout_handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            timeout_handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    timeout_metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &timeout_handle.client,
                &InspectionActorProjection::Cancelling(
                    timeout_metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            timeout_handle
                .client
                .deliver_worker_output(timeout_outputs.recv().await.unwrap());
            assert_eq!(
                timeout_handle.events.recv().await,
                Some(InspectionEvent::InspectionTimedOut {
                    metadata: timeout_metadata
                })
            );
            timeout_handle.driver.abort();
        }

        #[tokio::test]
        async fn presentations_own_resources_but_discarded_cancelling_payloads_release_them() {
            let completed_request = request(ModeSessionIdGenerator::new().next());
            let completed_frame = Arc::downgrade(&completed_request.frame);
            let completed_plan = Arc::downgrade(&completed_request.plan);
            let (mut completed_handle, mut completed_outputs) = actor_with_outcome(completed());
            completed_handle.client.submit(completed_request).await;
            assert!(completed_frame.upgrade().is_some());
            assert!(completed_plan.upgrade().is_some());
            completed_handle
                .client
                .deliver_worker_output(completed_outputs.recv().await.unwrap());
            let event = completed_handle.events.recv().await.unwrap();
            assert!(completed_frame.upgrade().is_some());
            assert!(completed_plan.upgrade().is_none());
            drop(event);
            assert!(completed_frame.upgrade().is_none());
            completed_handle.driver.abort();

            let cancelled_request = request(ModeSessionIdGenerator::new().next());
            let cancelled_frame = Arc::downgrade(&cancelled_request.frame);
            let cancelled_plan = Arc::downgrade(&cancelled_request.plan);
            let (mut cancelled_handle, mut cancelled_outputs) = actor_with_outcome(completed());
            let metadata = match cancelled_handle.client.submit(cancelled_request).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            cancelled_handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &cancelled_handle.client,
                &InspectionActorProjection::Cancelling(
                    metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            assert!(cancelled_frame.upgrade().is_some());
            assert!(cancelled_plan.upgrade().is_some());
            cancelled_handle
                .client
                .deliver_worker_output(cancelled_outputs.recv().await.unwrap());
            assert_eq!(
                cancelled_handle.events.recv().await,
                Some(InspectionEvent::InspectionTimedOut { metadata })
            );
            assert!(cancelled_frame.upgrade().is_none());
            assert!(cancelled_plan.upgrade().is_none());
            cancelled_handle.driver.abort();
        }

        #[tokio::test]
        async fn outcome_and_cancellation_deadline_are_arbitrated_in_both_mailbox_orders() {
            let (mut outcome_first, mut outputs) = actor_with_outcome(completed());
            let metadata = match outcome_first
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            outcome_first
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &outcome_first.client,
                &InspectionActorProjection::Cancelling(
                    metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            outcome_first
                .client
                .deliver_worker_output(outputs.recv().await.unwrap());
            assert_eq!(
                outcome_first.events.recv().await,
                Some(InspectionEvent::InspectionTimedOut {
                    metadata: metadata.clone()
                })
            );
            outcome_first
                .client
                .mailbox
                .send(ActorMessage::CancellationDeadline(
                    CancellationDeadlineElapsed(metadata.inspection_id()),
                ))
                .unwrap();
            assert!(matches!(
                outcome_first
                    .client
                    .submit(request(ModeSessionIdGenerator::new().next()))
                    .await,
                SubmitInspectionResponse::Accepted(_)
            ));
            outcome_first.driver.abort();

            let (deadline_first, mut outputs) = actor_with_outcome(completed());
            let metadata = match deadline_first
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            deadline_first
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &deadline_first.client,
                &InspectionActorProjection::Cancelling(
                    metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            deadline_first
                .client
                .mailbox
                .send(ActorMessage::CancellationDeadline(
                    CancellationDeadlineElapsed(metadata.inspection_id()),
                ))
                .unwrap();
            assert!(deadline_first.driver.await.is_err());
            drop(outputs.recv().await.unwrap());
        }

        #[tokio::test]
        async fn late_cancellation_after_completed_or_failed_event_cannot_change_next_task() {
            for outcome in [completed(), failed()] {
                let (mut handle, mut outputs) = actor_with_outcome(outcome);
                let sessions = ModeSessionIdGenerator::new();
                let old_session = sessions.next();
                handle.client.submit(request(old_session)).await;
                handle
                    .client
                    .deliver_worker_output(outputs.recv().await.unwrap());
                handle.events.recv().await.unwrap();

                let new_session = sessions.next();
                let new_metadata = match handle.client.submit(request(new_session)).await {
                    SubmitInspectionResponse::Accepted(metadata) => metadata,
                    other => panic!("unexpected response: {other:?}"),
                };
                handle
                    .client
                    .cancel_for_session(CancelInspectionForSession {
                        mode_session_id: old_session,
                    });
                assert_eq!(
                    handle.client.submit(request(new_session)).await,
                    SubmitInspectionResponse::Busy(new_metadata.clone())
                );
                assert_eq!(
                    *handle.client.projection().borrow(),
                    InspectionActorProjection::Running(new_metadata)
                );
                handle.driver.abort();
            }
        }

        #[tokio::test]
        async fn stale_output_deadlines_receipt_and_cancellation_are_isolated_from_next_task() {
            let (mut handle, mut outputs) = actor_with_outcome(completed());
            let sessions = ModeSessionIdGenerator::new();
            let old_session = sessions.next();
            let old_request = request(old_session);
            let stale_task_frame = Arc::clone(&old_request.frame);
            let stale_task_plan = Arc::clone(&old_request.plan);
            let old_metadata = match handle.client.submit(old_request).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            handle
                .client
                .deliver_worker_output(outputs.recv().await.unwrap());
            handle.events.recv().await.unwrap();

            let (stale_tx, mut stale_rx) = mpsc::unbounded_channel();
            let stale_worker =
                InspectionWorker::spawn_with_runner(stale_tx, Arc::new(|_| completed()));
            let (_, stale_observer) = CancellationTrigger::new();
            stale_worker
                .submit(ExecuteInspection {
                    metadata: old_metadata.clone(),
                    frame: stale_task_frame,
                    plan: stale_task_plan,
                    cancellation: stale_observer,
                })
                .unwrap();
            let stale_output = stale_rx.recv().await.unwrap();

            let new_session = sessions.next();
            let new_metadata = match handle.client.submit(request(new_session)).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            handle.client.deliver_worker_output(stale_output);
            handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    old_metadata.inspection_id(),
                )))
                .unwrap();
            handle
                .client
                .mailbox
                .send(ActorMessage::CancellationDeadline(
                    CancellationDeadlineElapsed(old_metadata.inspection_id()),
                ))
                .unwrap();
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: old_session,
                });
            assert_eq!(
                handle.client.submit(request(new_session)).await,
                SubmitInspectionResponse::Busy(new_metadata.clone())
            );
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(new_metadata)
            );
            assert!(handle.events.try_recv().is_err());
            stale_worker.close().await.unwrap();
            handle.driver.abort();
        }

        #[tokio::test]
        async fn cancelled_signal_from_previous_task_does_not_cancel_next_task() {
            let observed = Arc::new(Mutex::new(Vec::new()));
            let observed_by_runner = Arc::clone(&observed);
            let (output_tx, mut outputs) = mpsc::unbounded_channel();
            let worker = Arc::new(InspectionWorker::spawn_with_runner(
                output_tx,
                Arc::new(move |task| {
                    observed_by_runner
                        .lock()
                        .unwrap()
                        .push(task.cancellation.clone());
                    completed()
                }),
            ));
            let time = Arc::new(ManualTimeDriver::new());
            let mut handle = spawn_with_worker(
                worker,
                Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
                time.clone(),
                time,
                Duration::from_secs(30),
                Duration::from_secs(10),
            );
            let old_metadata = match handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            handle
                .client
                .mailbox
                .send(ActorMessage::ExecutionDeadline(ExecutionDeadlineElapsed(
                    old_metadata.inspection_id(),
                )))
                .unwrap();
            yield_until_projection(
                &handle.client,
                &InspectionActorProjection::Cancelling(
                    old_metadata.clone(),
                    CancellationReason::Timeout,
                ),
            )
            .await;
            handle
                .client
                .deliver_worker_output(outputs.recv().await.unwrap());
            handle.events.recv().await.unwrap();

            let new_metadata = match handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            let second_output = outputs.recv().await.unwrap();
            let observers = observed.lock().unwrap();
            assert!(observers[0].is_cancelled());
            assert!(!observers[1].is_cancelled());
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Running(new_metadata)
            );
            drop(observers);
            drop(second_output);
            handle.driver.abort();
        }
    }

    #[tokio::test]
    async fn production_worker_core_outputs_flow_directly_into_actor_mailbox() {
        for (rule, expected_decision) in [
            (DecisionRule::AlwaysPass, InspectionDecision::Pass),
            (DecisionRule::AlwaysFail, InspectionDecision::Fail),
        ] {
            let time = Arc::new(ManualTimeDriver::new());
            let (mut handle, worker) = spawn(
                Arc::new(FixedUtc(UtcTimestamp::new(42, 7).unwrap())),
                time.clone(),
                time,
            );
            let metadata = match handle
                .client
                .submit(request_with_rule(
                    ModeSessionIdGenerator::new().next(),
                    rule,
                ))
                .await
            {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            let event = handle.events.recv().await.unwrap();
            let presentation = match event {
                InspectionEvent::InspectionCompleted { presentation } => presentation,
                other => panic!("unexpected event: {other:?}"),
            };
            assert_eq!(presentation.metadata(), &metadata);
            assert_eq!(
                presentation.outcome(),
                &InspectionPresentationOutcome::Completed(InspectionCoreOutput {
                    decision: expected_decision,
                    measurements: vec![],
                    defects: vec![],
                    visualization: Visualization::None,
                })
            );
            assert_eq!(
                *handle.client.projection().borrow(),
                InspectionActorProjection::Idle
            );
            handle.client.close().await;
            worker.close().await.unwrap();
            handle.wait().await;
        }
    }

    #[tokio::test]
    async fn shutdown_waiter_reports_original_return_home_reason_after_worker_termination() {
        let (handle, mut outputs) = outcomes::actor_with_outcome(InspectionCoreOutcome::Cancelled);
        let session = ModeSessionIdGenerator::new().next();
        let metadata = match handle.client.submit(request(session)).await {
            SubmitInspectionResponse::Accepted(metadata) => metadata,
            other => panic!("unexpected response: {other:?}"),
        };
        handle
            .client
            .cancel_for_session(CancelInspectionForSession {
                mode_session_id: session,
            });
        yield_until_projection(
            &handle.client,
            &InspectionActorProjection::Cancelling(
                metadata.clone(),
                CancellationReason::ReturnHome,
            ),
        )
        .await;
        let shutdown = tokio::spawn({
            let client = handle.client.clone();
            async move {
                client
                    .cancel_current_for_shutdown(CancelCurrentForShutdown)
                    .await
            }
        });
        tokio::task::yield_now().await;
        assert!(!shutdown.is_finished());
        handle
            .client
            .deliver_worker_output(outputs.recv().await.unwrap());
        assert_eq!(
            shutdown.await.unwrap(),
            CancelCurrentForShutdownResponse::InspectionBecameIdle(Some(TerminatedTask {
                inspection_id: metadata.inspection_id(),
                fixed_cancellation_reason: CancellationReason::ReturnHome,
            }))
        );
        assert_eq!(
            *handle.client.projection().borrow(),
            InspectionActorProjection::Idle
        );
        handle.driver.abort();
    }

    mod close {
        use super::*;

        #[tokio::test]
        async fn idle_close_is_idempotent_and_releases_driver_and_channels() {
            let (mut handle, _, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let client = handle.client.clone();
            let projection = client.projection();

            let first = tokio::spawn({
                let client = client.clone();
                async move { client.close().await }
            });
            let second = tokio::spawn({
                let client = client.clone();
                async move { client.close().await }
            });
            assert_eq!(first.await.unwrap(), InspectionActorClosed);
            assert_eq!(second.await.unwrap(), InspectionActorClosed);
            assert_eq!(client.close().await, InspectionActorClosed);
            handle
                .driver
                .await
                .expect("closed actor driver must exit normally");
            assert!(projection.has_changed().is_err());
            assert!(handle.events.recv().await.is_none());

            let submit_after_close = tokio::spawn(async move {
                client
                    .submit(request(ModeSessionIdGenerator::new().next()))
                    .await
            });
            assert!(submit_after_close.await.is_err());
        }

        #[tokio::test]
        async fn close_while_running_panics_instead_of_confirming() {
            let (handle, _, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            handle
                .client
                .submit(request(ModeSessionIdGenerator::new().next()))
                .await;

            let client = handle.client.clone();
            let first = tokio::spawn({
                let client = client.clone();
                async move { client.close().await }
            });
            let second = tokio::spawn({
                let client = client.clone();
                async move { client.close().await }
            });
            assert!(first.await.is_err());
            assert!(second.await.is_err());
            assert!(handle.driver.await.is_err());
            assert!(
                tokio::spawn(async move { client.close().await })
                    .await
                    .is_err()
            );
        }

        #[tokio::test]
        async fn close_while_cancelling_panics_instead_of_confirming() {
            let (handle, _, _) = test_actor(Duration::from_secs(30), Duration::from_secs(10));
            let session = ModeSessionIdGenerator::new().next();
            let metadata = match handle.client.submit(request(session)).await {
                SubmitInspectionResponse::Accepted(metadata) => metadata,
                other => panic!("unexpected response: {other:?}"),
            };
            handle
                .client
                .cancel_for_session(CancelInspectionForSession {
                    mode_session_id: session,
                });
            yield_until_projection(
                &handle.client,
                &InspectionActorProjection::Cancelling(metadata, CancellationReason::ReturnHome),
            )
            .await;

            let close = tokio::spawn({
                let client = handle.client.clone();
                async move { client.close().await }
            });
            assert!(close.await.is_err());
            assert!(handle.driver.await.is_err());
        }
    }
}
