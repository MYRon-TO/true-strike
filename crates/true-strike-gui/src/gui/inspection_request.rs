//! Reliable replies identify the local request; snapshots only supply its progress.
use super::*;
use crate::app_controller::snapshot::{AcceptedInspectionStatus as Status, AcceptedInspectionView};
use crate::domain::id::ModeSessionId;
use crate::inspection::message::InspectionMetadata;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RequestKey {
    session: ModeSessionId,
    sequence: u64,
}

enum Reply {
    Waiting,
    Rejected(String),
    Accepted(InspectionId),
}

pub(super) struct Request {
    pub key: RequestKey,
    scope: InspectionScope,
    reply: Reply,
}

impl Shell {
    pub(super) fn can_start_production(&self) -> bool {
        let Some(runtime) = &self.started else {
            return false;
        };
        let Screen::Production(screen) = &runtime.snapshot.screen else {
            return false;
        };
        !self.command_in_flight && self.modify_observation.is_none()
            && matches!(runtime.snapshot.inspection_status, InspectionStatus::Idle)
            // The acceptance reply can arrive before the running snapshot.
            && !self.inspection_request.as_ref().is_some_and(|r| {
                matches!(r.reply, Reply::Accepted(_))
                    && matches!(r.status(screen.latest_accepted.as_ref()), None | Some(Status::Accepted))
            })
    }

    pub(super) fn begin_inspection(
        &mut self,
        session: ModeSessionId,
        scope: InspectionScope,
    ) -> RequestKey {
        self.request_sequence = self
            .request_sequence
            .checked_add(1)
            .expect("inspection request sequence exhausted");
        let key = RequestKey {
            session,
            sequence: self.request_sequence,
        };
        self.inspection_request = Some(Request {
            key,
            scope,
            reply: Reply::Waiting,
        });
        self.feedback.request_changed();
        key
    }

    pub(super) fn reconcile_request(&mut self, screen: &Screen) {
        let session = match screen {
            Screen::Edit(edit) => Some(edit.mode_session_id),
            Screen::Production(production) => Some(production.mode_session_id),
            _ => None,
        };
        if let Some(request) = &self.inspection_request
            && Some(request.key.session) != session
        {
            if matches!(request.reply, Reply::Waiting) {
                self.command_in_flight = false;
            }
            self.inspection_request = None;
        }
    }

    pub(super) fn inspection_reply(
        &mut self,
        key: RequestKey,
        response: Result<&InspectionMetadata, String>,
    ) -> bool {
        let Some(request) = self
            .inspection_request
            .as_mut()
            .filter(|r| r.key == key && matches!(r.reply, Reply::Waiting))
        else {
            return false;
        };
        request.reply = match response {
            Ok(metadata)
                if key.session == metadata.mode_session_id()
                    && &request.scope == metadata.scope() =>
            {
                Reply::Accepted(metadata.inspection_id())
            }
            Ok(_) => return false,
            Err(reason) => Reply::Rejected(format!("申请未受理：{reason}")),
        };
        self.command_in_flight = false;
        self.feedback.request_changed();
        true
    }
}

impl Request {
    pub(super) fn timed_out(&self, latest: Option<&AcceptedInspectionView>) -> bool {
        self.status(latest) == Some(Status::TimedOut)
    }

    pub(super) fn abnormal(&self, latest: Option<&AcceptedInspectionView>) -> bool {
        matches!(self.reply, Reply::Rejected(_))
            || matches!(self.status(latest), Some(Status::TimedOut | Status::Failed))
    }

    fn status(&self, latest: Option<&AcceptedInspectionView>) -> Option<Status> {
        let Reply::Accepted(id) = self.reply else {
            return None;
        };
        latest
            .filter(|a| {
                a.metadata.mode_session_id() == self.key.session && a.metadata.inspection_id() == id
            })
            .map(|a| a.status)
    }

    pub(super) fn owns_result(
        &self,
        latest: Option<&AcceptedInspectionView>,
        metadata: &InspectionMetadata,
    ) -> bool {
        matches!(
            self.status(latest),
            Some(Status::Completed | Status::Failed)
        ) && self.key.session == metadata.mode_session_id()
            && matches!(self.reply, Reply::Accepted(id) if id == metadata.inspection_id())
    }

    pub(super) fn summary(&self, latest: Option<&AcceptedInspectionView>) -> String {
        self.summary_with_activity(latest, &InspectionStatus::Idle)
    }

    pub(super) fn summary_with_activity(
        &self,
        latest: Option<&AcceptedInspectionView>,
        activity: &InspectionStatus,
    ) -> String {
        let scope = match &self.scope {
            InspectionScope::Channel(id) => format!("单路 {}", id.as_str()),
            InspectionScope::Workpiece => "整件".into(),
        };
        let state = match &self.reply {
            Reply::Waiting => "等待响应".to_owned(),
            Reply::Rejected(reason) => reason.clone(),
            Reply::Accepted(id) => {
                let status = match self.status(latest) {
                    None | Some(Status::Accepted)
                        if matches!(activity, InspectionStatus::Cancelling { metadata, .. }
                        if metadata.mode_session_id() == self.key.session && metadata.inspection_id() == *id) =>
                    {
                        "取消中，无本次结果"
                    }
                    None => "已受理",
                    Some(Status::Accepted) => "已受理，执行中",
                    Some(Status::TimedOut) => "已超时，无本次结果",
                    Some(Status::Completed) => "已完成",
                    Some(Status::Failed) => "执行失败，无整件结论",
                };
                format!("#{} · {status}", id.get())
            }
        };
        format!("本次{scope} · {state}")
    }
}
