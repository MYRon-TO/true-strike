//! Controller timings are independent of the worker's execution deadline.
use super::{
    InspectionKind, InspectionScope, StartProductionInspectionResponse, StartTestInspectionResponse,
};
use crate::domain::id::{InspectionId, ModeSessionId};
use crate::inspection::message::InspectionMetadata;
use std::{collections::HashMap, time::Instant};

#[derive(Default)]
pub(super) struct Timings(HashMap<(ModeSessionId, InspectionId), RequestTimer>);

pub(super) struct RequestTimer {
    start: Instant,
    kind: InspectionKind,
    scope: InspectionScope,
}

impl RequestTimer {
    pub(super) fn test(start: Instant, scope: InspectionScope) -> Self {
        Self {
            start,
            kind: InspectionKind::Test,
            scope,
        }
    }

    pub(super) fn production(start: Instant) -> Self {
        Self {
            start,
            kind: InspectionKind::Production,
            scope: InspectionScope::Workpiece,
        }
    }

    fn record(
        self,
        session: Option<ModeSessionId>,
        inspection: Option<InspectionId>,
        outcome: &str,
        reason: Option<&str>,
    ) {
        let elapsed_us = self.start.elapsed().as_micros();
        tracing::info!(
            session_id = session.map(ModeSessionId::get), inspection_id = inspection.map(InspectionId::get),
            kind = ?self.kind, scope = ?self.scope, outcome, reason, elapsed_us,
            "controller inspection"
        );
    }

    pub(super) fn reject(self, session: Option<ModeSessionId>, reason: &str) {
        self.record(session, None, "rejected", Some(reason));
    }
}

impl Timings {
    pub(super) fn production_response(
        &mut self,
        started: Instant,
        session: Option<ModeSessionId>,
        response: &StartProductionInspectionResponse,
    ) {
        use StartProductionInspectionResponse as Response;
        let timer = RequestTimer::production(started);
        let reason = match response {
            Response::InspectionAccepted(metadata) => return self.accept(metadata, timer),
            Response::Busy(_) => "Busy",
            Response::NoFrame(_) => "NoFrame",
            Response::CameraUnavailable(_) => "CameraUnavailable",
            Response::InvalidMode(_) => "InvalidMode",
            Response::ShuttingDown => "ShuttingDown",
        };
        timer.reject(session, reason);
    }

    pub(super) fn test_response(
        &mut self,
        timer: RequestTimer,
        session: ModeSessionId,
        response: &StartTestInspectionResponse,
    ) {
        use StartTestInspectionResponse as Response;
        let reason = match response {
            Response::InspectionAccepted(metadata) => return self.accept(metadata, timer),
            Response::Busy(_) => "Busy",
            Response::NoFrame(_) => "NoFrame",
            Response::CameraUnavailable(_) => "CameraUnavailable",
            Response::ConfigInvalid { .. } => "ConfigInvalid",
            Response::InvalidMode(_) => "InvalidMode",
            Response::ShuttingDown => "ShuttingDown",
        };
        timer.reject(Some(session), reason);
    }

    fn accept(&mut self, metadata: &InspectionMetadata, timer: RequestTimer) {
        // Idle may be projected before the preceding result event is consumed.
        self.0.insert(
            (metadata.mode_session_id(), metadata.inspection_id()),
            timer,
        );
    }

    pub(super) fn finish(
        &mut self,
        session: ModeSessionId,
        inspection: InspectionId,
        outcome: &str,
    ) {
        if let Some(timer) = self.0.remove(&(session, inspection)) {
            timer.record(Some(session), Some(inspection), outcome, None);
        }
    }

    // A session exit retires its results; no cancellation event is guaranteed.
    pub(super) fn cancel(self, reason: &str) {
        for ((session, inspection), timer) in self.0 {
            timer.record(Some(session), Some(inspection), "cancelled", Some(reason));
        }
    }
}
