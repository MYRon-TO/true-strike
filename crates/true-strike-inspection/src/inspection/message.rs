//! Pure protocol values shared by the Inspection Actor and Worker.

use std::sync::Arc;

use crate::domain::{
    frame::Frame,
    id::{FrameId, InspectionId, ModeSessionId, SchemeId},
    time::UtcTimestamp,
};
use crate::inspection::{
    cancellation::CancellationObserver,
    presentation::InspectionPresentation,
    result::{InspectionCoreOutput, InspectionError},
};
use crate::inspection_plan::InspectionPlan;

/// The application workflow that requested an inspection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InspectionKind {
    Test,
    Production,
}

/// Immutable business identity and provenance for one accepted inspection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InspectionMetadata {
    inspection_id: InspectionId,
    mode_session_id: ModeSessionId,
    inspection_kind: InspectionKind,
    frame_id: FrameId,
    scheme_id: SchemeId,
    scheme_revision: u64,
    started_at: UtcTimestamp,
}

impl InspectionMetadata {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        inspection_id: InspectionId,
        mode_session_id: ModeSessionId,
        inspection_kind: InspectionKind,
        frame_id: FrameId,
        scheme_id: SchemeId,
        scheme_revision: u64,
        started_at: UtcTimestamp,
    ) -> Self {
        Self {
            inspection_id,
            mode_session_id,
            inspection_kind,
            frame_id,
            scheme_id,
            scheme_revision,
            started_at,
        }
    }

    pub const fn inspection_id(&self) -> InspectionId {
        self.inspection_id
    }
    pub const fn mode_session_id(&self) -> ModeSessionId {
        self.mode_session_id
    }
    pub const fn inspection_kind(&self) -> InspectionKind {
        self.inspection_kind
    }
    pub const fn frame_id(&self) -> FrameId {
        self.frame_id
    }
    pub fn scheme_id(&self) -> &SchemeId {
        &self.scheme_id
    }
    pub const fn scheme_revision(&self) -> u64 {
        self.scheme_revision
    }
    pub const fn started_at(&self) -> UtcTimestamp {
        self.started_at
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancellationReason {
    Timeout,
    ReturnHome,
    Shutdown,
}

#[derive(Debug)]
pub struct SubmitInspection {
    pub mode_session_id: ModeSessionId,
    pub inspection_kind: InspectionKind,
    pub frame: Arc<Frame>,
    pub plan: Arc<InspectionPlan>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SubmitInspectionResponse {
    Accepted(InspectionMetadata),
    Busy(InspectionMetadata),
}

#[derive(Debug)]
pub struct ExecuteInspection {
    pub metadata: InspectionMetadata,
    pub frame: Arc<Frame>,
    pub plan: Arc<InspectionPlan>,
    pub cancellation: CancellationObserver,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkerOutcome {
    Completed(InspectionId, InspectionCoreOutput),
    Failed(InspectionId, InspectionError),
    Cancelled(InspectionId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CancelInspectionForSession {
    pub mode_session_id: ModeSessionId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionDeadlineElapsed(pub InspectionId);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CancellationDeadlineElapsed(pub InspectionId);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CancelCurrentForShutdown;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TerminatedTask {
    pub inspection_id: InspectionId,
    pub fixed_cancellation_reason: CancellationReason,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CancelCurrentForShutdownResponse {
    InspectionBecameIdle(Option<TerminatedTask>),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CloseInspectionWorker;
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InspectionWorkerClosed;
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CloseInspectionActor;
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InspectionActorClosed;

#[derive(Clone, Debug, PartialEq)]
pub enum InspectionEvent {
    InspectionCompleted {
        presentation: InspectionPresentation,
    },
    InspectionFailed {
        presentation: InspectionPresentation,
    },
    InspectionTimedOut {
        metadata: InspectionMetadata,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InspectionActorProjection {
    Idle,
    Running(InspectionMetadata),
    Cancelling(InspectionMetadata, CancellationReason),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator};
    use crate::inspection::result::{DecisionRuleKind, InspectionDecision, Visualization};

    fn metadata() -> InspectionMetadata {
        InspectionMetadata::new(
            InspectionIdGenerator::new().next(),
            ModeSessionIdGenerator::new().next(),
            InspectionKind::Test,
            FrameIdGenerator::new().next(),
            SchemeId::new("scheme").unwrap(),
            7,
            UtcTimestamp::new(123, 456).unwrap(),
        )
    }

    #[test]
    fn metadata_preserves_every_required_field() {
        let value = metadata();
        assert_eq!(value.inspection_id().get(), 1);
        assert_eq!(value.mode_session_id().get(), 1);
        assert_eq!(value.inspection_kind(), InspectionKind::Test);
        assert_eq!(value.frame_id().get(), 1);
        assert_eq!(value.scheme_id().as_str(), "scheme");
        assert_eq!(value.scheme_revision(), 7);
        assert_eq!(value.started_at(), UtcTimestamp::new(123, 456).unwrap());
    }

    #[test]
    fn cancellation_reasons_are_closed_and_distinct() {
        let reasons = [
            CancellationReason::Timeout,
            CancellationReason::ReturnHome,
            CancellationReason::Shutdown,
        ];
        assert_eq!(reasons.len(), 3);
        assert_ne!(reasons[0], reasons[1]);
        assert_ne!(reasons[1], reasons[2]);
    }

    #[test]
    fn worker_outcomes_retain_the_correlating_inspection_id() {
        let id = metadata().inspection_id();
        let output = InspectionCoreOutput {
            decision: InspectionDecision::Pass,
            stage_outputs: vec![],
            measurements: vec![],
            defects: vec![],
            visualization: Visualization::None,
        };
        let outcomes = [
            WorkerOutcome::Completed(id, output),
            WorkerOutcome::Failed(
                id,
                InspectionError::DecisionEvaluationFailed {
                    decision_rule_kind: DecisionRuleKind::AlwaysPass,
                    code: "decision.failed".into(),
                    diagnostic: "test failure".into(),
                },
            ),
            WorkerOutcome::Cancelled(id),
        ];
        for outcome in outcomes {
            let actual = match outcome {
                WorkerOutcome::Completed(id, _)
                | WorkerOutcome::Failed(id, _)
                | WorkerOutcome::Cancelled(id) => id,
            };
            assert_eq!(actual, id);
        }
    }

    #[test]
    fn timeout_event_and_projection_expose_only_protocol_values() {
        let metadata = metadata();
        let timeout = InspectionEvent::InspectionTimedOut {
            metadata: metadata.clone(),
        };
        assert_eq!(
            timeout,
            InspectionEvent::InspectionTimedOut {
                metadata: metadata.clone()
            }
        );
        assert_eq!(
            InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::Timeout),
            InspectionActorProjection::Cancelling(metadata, CancellationReason::Timeout)
        );
    }
}
