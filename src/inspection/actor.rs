//! Serialized ownership boundary for Inspection Actor state and submissions.
#![allow(
    dead_code,
    reason = "later actor plan steps consume the complete contexts and production spawn boundary"
)]

use std::{sync::Arc, time::Duration};

use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{
    config::INSPECTION_EXECUTION_TIMEOUT,
    domain::{
        id::InspectionIdGenerator,
        time::{DeadlineTimer, MonotonicClock, UtcClock},
    },
    inspection::{
        cancellation::CancellationTrigger,
        message::{
            ExecuteInspection, ExecutionDeadlineElapsed, InspectionActorProjection,
            InspectionMetadata, SubmitInspection, SubmitInspectionResponse,
        },
        worker::InspectionWorker,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InspectionActorLifecycle {
    Active,
    Closing,
    Closed,
}

pub struct RunningContext {
    metadata: InspectionMetadata,
    execution_started: crate::domain::time::MonotonicInstant,
    execution_deadline: crate::domain::time::MonotonicInstant,
    cancellation: CancellationTrigger,
    frame: Arc<crate::domain::frame::Frame>,
    plan: Arc<crate::scheme::plan::InspectionPlan>,
    execution_timer: JoinHandle<()>,
}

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
    ExecutionDeadline(ExecutionDeadlineElapsed),
}

#[derive(Clone)]
pub struct InspectionActorClient {
    mailbox: mpsc::UnboundedSender<ActorMessage>,
    projection: watch::Receiver<InspectionActorProjection>,
}

impl InspectionActorClient {
    pub async fn submit(&self, request: SubmitInspection) -> SubmitInspectionResponse {
        let (response_tx, response_rx) = oneshot::channel();
        self.mailbox
            .send(ActorMessage::Submit(request, response_tx))
            .expect("inspection actor mailbox unexpectedly closed");
        response_rx
            .await
            .expect("inspection actor dropped a submit response")
    }

    pub fn projection(&self) -> watch::Receiver<InspectionActorProjection> {
        self.projection.clone()
    }
}

pub struct InspectionActorHandle {
    pub client: InspectionActorClient,
    driver: JoinHandle<()>,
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
    execution_timeout: Duration,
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
}

pub(crate) fn spawn(
    worker: InspectionWorker,
    utc_clock: Arc<dyn UtcClock>,
    time: Arc<dyn MonotonicClock>,
    timer: Arc<dyn DeadlineTimer>,
) -> InspectionActorHandle {
    spawn_with_worker(
        Arc::new(worker),
        utc_clock,
        time,
        timer,
        INSPECTION_EXECUTION_TIMEOUT,
    )
}

fn spawn_with_worker(
    worker: Arc<dyn WorkerSubmission>,
    utc_clock: Arc<dyn UtcClock>,
    time: Arc<dyn MonotonicClock>,
    timer: Arc<dyn DeadlineTimer>,
    execution_timeout: Duration,
) -> InspectionActorHandle {
    let (mailbox, mut receiver) = mpsc::unbounded_channel();
    let (projection_tx, projection_rx) = watch::channel(InspectionActorProjection::Idle);
    let client = InspectionActorClient {
        mailbox: mailbox.clone(),
        projection: projection_rx,
    };
    let driver = tokio::spawn(async move {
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
            execution_timeout,
        };
        while let Some(message) = receiver.recv().await {
            match message {
                ActorMessage::Submit(request, response) => response
                    .send(state.submit(request))
                    .unwrap_or_else(|_| panic!("submit response receiver unexpectedly closed")),
                ActorMessage::ExecutionDeadline(message) => {
                    let _ = message;
                    // Deadline arbitration is deliberately implemented by plan step 4.
                }
            }
        }
        panic!("inspection actor mailbox unexpectedly closed");
    });
    InspectionActorHandle { client, driver }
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
        inspection::message::InspectionKind,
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
            decision_rule: DecisionRule::AlwaysPass,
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
}
