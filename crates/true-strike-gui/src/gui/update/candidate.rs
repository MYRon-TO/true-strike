//! Correlation and release of local authoring requests. A form generation is
//! separate from a request ID: extracting twice from identical inputs is legal.
use super::*;
use crate::application::authoring::{AuthoringToken, ColorTargetCandidate, ShapeTemplateCandidate};
use operator_editor::OperatorEditorKind as Kind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::gui) struct Request {
    session: crate::domain::id::ModeSessionId,
    form: u64,
    serial: u64,
}
impl Request {
    pub(in crate::gui) fn start(
        state: &mut workspace::State,
        session: crate::domain::id::ModeSessionId,
    ) -> Self {
        state.authoring_serial += 1;
        Self {
            session,
            form: state.generation,
            serial: state.authoring_serial,
        }
    }
    pub(super) fn deliver(self, shell: &mut Shell, message: Message) -> Task<Message> {
        if shell.edit_session_id == Some(self.session)
            && shell.workspace.authoring_serial == self.serial
        {
            shell.workspace.authoring_serial += 1;
            if shell.workspace.generation == self.form {
                return update(shell, message);
            }
            shell.command_in_flight = false;
        }
        let token = match message {
            Message::ColorTargetExtracted(ExtractColorTargetResponse::Candidate(c)) => {
                Some(c.token().clone())
            }
            Message::ShapeExtracted(_, ExtractShapeTemplateResponse::Candidate(c)) => {
                Some(c.token().clone())
            }
            _ => None,
        };
        cancel_candidate_task(shell, token)
    }
}

fn owner<'a>(shell: &'a Shell, t: &AuthoringToken, kind: Kind) -> Option<&'a EditScreenSnapshot> {
    let screen = workspace::screen(shell)?;
    if shell.edit_channel.as_ref() != Some(t.channel_id())
        || screen.mode_session_id != t.mode_session_id()
        || screen.draft.draft_version != t.draft_version()
    {
        return None;
    }
    let channel = screen
        .draft
        .channels
        .iter()
        .find(|c| &c.channel_id == t.channel_id())?;
    if let Some(new) = shell.new_stage_editor {
        (new == kind && shell.selected_new_operator.as_ref() == Some(t.operator_id()))
            .then_some(screen)
    } else {
        let id = t.stage_id()?;
        (!shell.workspace.new_stage
            && shell.stage_selection.selected() == Some(id)
            && channel
                .stages
                .iter()
                .any(|s| &s.stage_id == id && &s.operator_id == t.operator_id()))
        .then_some(screen)
    }
}

pub(super) fn color(shell: &Shell, c: &ColorTargetCandidate) -> bool {
    let Some(screen) = owner(shell, c.token(), Kind::ColorMeanMatch) else {
        return false;
    };
    if shell.new_stage_editor.is_some() {
        c.stage_id()
            == &operator_editor::generate_stage_id_for(
                &screen.draft,
                c.token().operator_id().as_str(),
            )
            && shell.insert_form.roi().ok() == Some(c.source_roi)
    } else {
        matches!(screen.draft.editors.get(c.stage_id()),Some(EditorValues::Color(values)) if values.roi==c.source_roi)
    }
}
pub(super) fn shape(shell: &Shell, c: &ShapeTemplateCandidate) -> bool {
    let Some(screen) = owner(shell, c.token(), Kind::ShapeTemplateMatch) else {
        return false;
    };
    match c.token().stage_id() {
        Some(id)
            if shell.new_stage_editor.is_some()
                || !matches!(screen.draft.editors.get(id), Some(EditorValues::Shape(..))) =>
        {
            return false;
        }
        None if shell.new_stage_editor.is_none() => return false,
        _ => {}
    }
    shell.shape_form.extraction_values().ok() == Some((c.search_roi, c.preprocessing))
}

pub(super) fn resume_shape(shell: &mut Shell) {
    if shell.new_stage_editor == Some(Kind::ShapeTemplateMatch)
        && shell.shape_authoring.is_idle()
        && let Some(screen) = workspace::screen(shell)
    {
        let context = (screen.mode_session_id, screen.draft.draft_version);
        shell
            .shape_authoring
            .begin_new_roi(context.0, context.1, false);
    }
}

pub(super) fn expired(shell: &mut Shell, token: AuthoringToken) -> Task<Message> {
    shell.color_extraction.cancel();
    shell.shape_authoring.cancel();
    resume_shape(shell);
    shell.workspace.view_candidate = false;
    shell.workspace.candidate_expired = true;
    shell.workspace.extraction_note = None;
    shell.notice = Some("候选已过期，请重新提取".into());
    cancel_candidate_task(shell, Some(token))
}

pub(super) fn check_source(shell: &mut Shell) -> Task<Message> {
    let stale = shell
        .color_extraction
        .candidate()
        .filter(|c| !color(shell, c))
        .map(|c| c.token().clone())
        .or_else(|| {
            shell
                .shape_authoring
                .candidate()
                .filter(|c| !shape(shell, c))
                .map(|c| c.token().clone())
        });
    if let Some(token) = stale {
        expired(shell, token)
    } else {
        Task::none()
    }
}
