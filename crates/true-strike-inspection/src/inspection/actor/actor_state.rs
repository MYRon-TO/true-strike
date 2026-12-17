//! Serialized Inspection Actor state machine.

use super::*;

use crate::inspection::result::InspectionError;
use tracing::{error, info};

pub(super) struct ActorState {
    pub(super) lifecycle: InspectionActorLifecycle,
    pub(super) task: InspectionTaskState,
    pub(super) ids: InspectionIdGenerator,
    pub(super) worker: Arc<dyn WorkerSubmission>,
    pub(super) utc_clock: Arc<dyn UtcClock>,
    pub(super) monotonic_clock: Arc<dyn MonotonicClock>,
    pub(super) timer: Arc<dyn DeadlineTimer>,
    pub(super) mailbox: mpsc::UnboundedSender<ActorMessage>,
    pub(super) projection: watch::Sender<InspectionActorProjection>,
    pub(super) events: mpsc::UnboundedSender<InspectionEvent>,
    pub(super) execution_timeout: Duration,
    pub(super) cancellation_grace_period: Duration,
}

fn presentation_stage_identities(
    plan: &crate::inspection_plan::InspectionTaskPlan,
) -> Vec<PresentationStageIdentity> {
    plan.stages()
        .map(|(channel_id, stage)| {
            PresentationStageIdentity::new(
                channel_id.clone(),
                stage.stage_id().clone(),
                stage.display_name().to_owned(),
            )
        })
        .collect()
}

impl ActorState {
    pub(super) fn submit(&mut self, request: SubmitInspection) -> SubmitInspectionResponse {
        assert_eq!(self.lifecycle, InspectionActorLifecycle::Active);
        if let Some(metadata) = self.task.active_metadata() {
            return SubmitInspectionResponse::Busy(metadata.clone());
        }

        request.assert_valid();
        let inspection_id = self.ids.next();
        let started_at = self
            .utc_clock
            .now()
            .expect("UTC clock failed while accepting inspection");
        let metadata = InspectionMetadata::new(
            inspection_id,
            request.mode_session_id,
            request.inspection_kind,
            request.scope,
            request.frame_set.frame_ids(),
            request.plan.scheme_id().clone(),
            request.plan.revision(),
            started_at,
        );
        let (cancellation, observer) = CancellationTrigger::new();
        self.worker.submit(ExecuteInspection {
            metadata: metadata.clone(),
            frame_set: request.frame_set.clone(),
            plan: request.plan.clone(),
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
            frame_set: request.frame_set,
            plan: request.plan,
            execution_timer,
        });
        self.projection.send_replace(self.task.projection());
        info!(
            "inspection accepted: id={:?}, session={:?}, kind={:?}, scope={:?}, frames={:?}",
            metadata.inspection_id(),
            metadata.mode_session_id(),
            metadata.inspection_kind(),
            metadata.scope(),
            metadata.frame_ids()
        );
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
        info!("inspection cancellation: id={inspection_id:?}, reason={reason:?}");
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

    pub(super) fn execution_deadline(&mut self, message: ExecutionDeadlineElapsed) {
        let matches = matches!(
            &self.task,
            InspectionTaskState::Running(context)
                if context.metadata.inspection_id() == message.0
        );
        if matches {
            self.begin_cancellation(CancellationReason::Timeout, None);
        }
    }

    pub(super) fn cancel_for_session(&mut self, message: CancelInspectionForSession) {
        let matches = matches!(
            &self.task,
            InspectionTaskState::Running(context)
                if context.metadata.mode_session_id() == message.mode_session_id
        );
        if matches {
            self.begin_cancellation(CancellationReason::ReturnHome, None);
        }
    }

    pub(super) fn cancel_for_shutdown(
        &mut self,
        response: oneshot::Sender<CancelCurrentForShutdownResponse>,
    ) {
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

    pub(super) fn cancellation_deadline(&self, message: CancellationDeadlineElapsed) {
        if matches!(
            &self.task,
            InspectionTaskState::Cancelling(context)
                if context.running.metadata.inspection_id() == message.0
        ) {
            panic!("inspection worker exceeded cancellation grace period");
        }
    }

    pub(super) fn worker_output(&mut self, envelope: WorkerOutputEnvelope) {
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
                    WorkerOutcome::Completed(_, result) => {
                        info!("inspection completed: id={outcome_id:?}");
                        InspectionEvent::InspectionCompleted {
                            presentation: InspectionPresentation::new(
                                context.metadata.clone(),
                                context.frame_set.clone(),
                                presentation_stage_identities(&context.plan),
                                InspectionPresentationOutcome::Completed(result),
                            ),
                        }
                    }
                    WorkerOutcome::Failed(_, error) => {
                        let code = match &error {
                            InspectionError::OperatorExecutionFailed { code, .. }
                            | InspectionError::DecisionEvaluationFailed { code, .. } => {
                                code.as_str()
                            }
                        };
                        info!("inspection failed: id={outcome_id:?}, code={code}, error={error:?}");
                        InspectionEvent::InspectionFailed {
                            presentation: InspectionPresentation::new(
                                context.metadata.clone(),
                                context.frame_set.clone(),
                                presentation_stage_identities(&context.plan),
                                InspectionPresentationOutcome::Failed(error),
                            ),
                        }
                    }
                    WorkerOutcome::Cancelled(_) => {
                        error!(
                            "inspection invariant violated: running inspection produced a cancelled worker outcome (id={outcome_id:?})"
                        );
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
                info!("inspection cancelled: id={inspection_id:?}, reason={fixed_reason:?}");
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
                    info!("inspection timed out: id={:?}", metadata.inspection_id());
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
