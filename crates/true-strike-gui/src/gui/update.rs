use super::*;

use super::texts::{
    enter_edit_response_text, enter_response_text, extract_color_response_text, form_error_text,
    inspection_response_text, save_response_text, shape_extraction_response_text,
    test_response_text, validate_response_text,
};

pub(super) mod candidate;
mod update_editing;
mod update_extraction;
mod update_flows;
pub(super) mod update_session;

use update_editing::update_editing;
use update_extraction::update_extraction;
use update_flows::update_flows;
use update_session::update_session;

pub(super) fn update(shell: &mut Shell, message: Message) -> Task<Message> {
    let check = matches!(
        message,
        Message::EditInsertField(..) | Message::EditShapeField(..) | Message::RoiReleased(_)
    ) && !operator_editor::editor_locked(shell);
    let task = dispatch(shell, message);
    let task = if check {
        Task::batch([task, candidate::check_source(shell)])
    } else {
        task
    };
    result_views::observe(shell);
    task
}

fn dispatch(shell: &mut Shell, message: Message) -> Task<Message> {
    if !shutdown::allows_message(shell.shutdown, &message) {
        return Task::none();
    }
    // A focused input may still receive keyboard events below a pointer shield.
    if shell.devices.refresh_prompt {
        match &message {
            Message::WindowClose | Message::Exit => shell.devices.refresh_prompt = false,
            Message::Pair(pairing::Action::Refresh(false) | pairing::Action::Restart)
            | Message::Refresh
            | Message::ShutdownFinished(_) => (),
            _ => return Task::none(),
        }
    }
    if let Message::AuthoringReply(request, reply) = message {
        return request.deliver(shell, *reply);
    }
    if let Message::EditReply(session, reply) = message {
        return if shell.edit_session_id == Some(session) {
            update(shell, *reply)
        } else {
            Task::none()
        };
    }
    if let Message::Workspace(action) = message {
        return workspace::handle(shell, action);
    }
    if workspace::guard(shell, &message) {
        return Task::none();
    }
    if let Message::Feedback(action) = message {
        shell.feedback.handle(action);
        return Task::none();
    }
    if let Message::Layout(action) = message {
        shell.workspace.layout.update(action);
        return Task::none();
    }
    let message = match interaction::handle(shell, message) {
        Ok(task) => return task,
        Err(message) => message,
    };
    if operator_editor::editor_locked(shell)
        && matches!(
            message,
            Message::EditShapeField(..)
                | Message::EditShapeDisplayName(_)
                | Message::SubmitShapeParameters
                | Message::SetShapeToleranceMode(_)
                | Message::SetShapeTolerancePercent(_)
                | Message::EditShapeTolerancePercent(_)
                | Message::EditName(_)
                | Message::SubmitName
                | Message::EditStageDisplayName(_)
                | Message::SubmitStageDisplayName
                | Message::EditStageField(..)
                | Message::EditInsertField(..)
                | Message::SetStageToleranceMode(..)
                | Message::SetStageTolerancePercent(..)
                | Message::EditStageTolerancePercent(..)
                | Message::SetInsertToleranceMode(_)
                | Message::SetInsertTolerancePercent(_)
                | Message::EditInsertTolerancePercent(_)
                | Message::EditInsertDisplayName(_)
                | Message::InsertStage
                | Message::RemoveStage(_)
                | Message::MoveStageUp(_)
                | Message::MoveStageDown(_)
                | Message::ToggleStage(_)
                | Message::SubmitStageParameters(_)
                | Message::SetDecisionRule(_)
                | Message::ReplaceExpressionNode(_)
                | Message::AddExpressionOperand(_)
                | Message::RemoveExpressionOperand { .. }
                | Message::EditExpressionValue(_)
                | Message::SetLiteralKind(_)
                | Message::SetComparisonOperator(_)
                | Message::SelectExpressionChannel(_)
                | Message::SelectExpressionStage(_)
                | Message::SelectExpressionField(..)
                | Message::SubmitDecisionRule
        )
    {
        return Task::none();
    }

    match message {
        Message::EditReply(..)
        | Message::AuthoringReply(..)
        | Message::Workspace(_)
        | Message::Feedback(_)
        | Message::Layout(_)
        | Message::RoiPressed(..)
        | Message::RoiMoved(_)
        | Message::RoiReleased(_)
        | Message::LeaveSave
        | Message::LeaveDiscard
        | Message::LeaveCancel => {
            unreachable!("local interaction messages are handled before command dispatch")
        }
        Message::Pair(action) => pairing::update(shell, action),
        Message::Channel(action) => channels::update(shell, action),
        Message::Start
        | Message::Started(_)
        | Message::Refresh
        | Message::Exit
        | Message::WindowClose
        | Message::ShutdownFinished(_)
        | Message::ChooseFile
        | Message::FileChosen(_)
        | Message::CreateFile
        | Message::FileCreated(_)
        | Message::FirstChannelId(_)
        | Message::FirstChannelName(_)
        | Message::ListChannels
        | Message::ChannelsListed(..)
        | Message::SelectProductionStage(..)
        | Message::SelectResult(..)
        | Message::EnterProduction
        | Message::Entered(..)
        | Message::EnterEdit
        | Message::EnteredEdit(..)
        | Message::SelectStage(_) => update_session(shell, message),
        Message::ExtractColorTarget
        | Message::ExtractNewColorTarget
        | Message::ColorTargetExtracted(_)
        | Message::NewColorTargetConfirmed(_)
        | Message::CancelColorTarget
        | Message::ConfirmColorTarget
        | Message::SelectNewOperator(_)
        | Message::AddSelectedOperator
        | Message::CancelNewStage
        | Message::EditShapeField(..)
        | Message::SetShapeToleranceMode(_)
        | Message::SetShapeTolerancePercent(_)
        | Message::EditShapeTolerancePercent(_)
        | Message::EditShapeDisplayName(_)
        | Message::ExtractNewShape
        | Message::ExtractExistingShape
        | Message::ShapeExtracted(..)
        | Message::CancelShapeAuthoring
        | Message::ConfirmShapeCandidate
        | Message::SubmitShapeParameters => update_extraction(shell, message),
        Message::EditName(_)
        | Message::EditStageDisplayName(_)
        | Message::SubmitStageDisplayName
        | Message::SubmitName
        | Message::EditStageField(..)
        | Message::EditInsertField(..)
        | Message::SetStageToleranceMode(..)
        | Message::SetStageTolerancePercent(..)
        | Message::EditStageTolerancePercent(..)
        | Message::SetInsertToleranceMode(_)
        | Message::SetInsertTolerancePercent(_)
        | Message::EditInsertTolerancePercent(_)
        | Message::EditInsertDisplayName(_)
        | Message::InsertStage
        | Message::RemoveStage(_)
        | Message::MoveStageUp(_)
        | Message::MoveStageDown(_)
        | Message::ToggleStage(_)
        | Message::SubmitStageParameters(_)
        | Message::SetDecisionRule(_)
        | Message::SelectExpressionNode(_)
        | Message::ReplaceExpressionNode(_)
        | Message::AddExpressionOperand(_)
        | Message::RemoveExpressionOperand { .. }
        | Message::SetLiteralKind(_)
        | Message::EditExpressionValue(_)
        | Message::SelectExpressionChannel(_)
        | Message::SelectExpressionStage(_)
        | Message::SelectExpressionField(..)
        | Message::SetComparisonOperator(_)
        | Message::SubmitDecisionRule => update_editing(shell, message),
        Message::SubmitMutation(_)
        | Message::Modified(_)
        | Message::ValidateDraft
        | Message::Validated(_)
        | Message::SaveDraft
        | Message::Saved(_)
        | Message::StartTestInspection(_)
        | Message::TestInspectionStarted(..)
        | Message::StartInspection
        | Message::InspectionStarted(..)
        | Message::ReturnHome
        | Message::ReturnedHome(_) => update_flows(shell, message),
    }
}

fn command_task<F, Fut>(shell: &mut Shell, operation: F) -> Task<Message>
where
    F: FnOnce(AppControllerClient) -> Fut,
    Fut: std::future::Future<Output = Message> + Send + 'static,
{
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    if shell.command_in_flight || shell.modify_observation.is_some() {
        return Task::none();
    }
    shell.command_in_flight = true;
    let session = shell.edit_session_id;
    Task::perform(operation(runtime.client.clone()), move |message| {
        edit_reply(session, message)
    })
}

pub(super) fn edit_reply(
    session: Option<crate::domain::id::ModeSessionId>,
    message: Message,
) -> Message {
    match session {
        Some(session) => Message::EditReply(session, Box::new(message)),
        None => message,
    }
}

pub(super) fn finish_modify(shell: &mut Shell, succeeded: bool, notice: Option<String>) {
    shell.command_in_flight = false;
    shell.modify_observation = None;
    shell.notice = notice;
    if matches!(
        shell.workspace.submitting,
        Some(EditRequest::ConfirmColor { .. } | EditRequest::ConfirmShape { .. })
    ) {
        shell.workspace.close_candidate();
        if !succeeded {
            shell.workspace.extraction_note = Some(format!(
                "{}；请重新提取。",
                shell.notice.as_deref().unwrap_or("候选应用失败")
            ));
            candidate::resume_shape(shell);
        }
    }
    if !succeeded {
        channels::modify_failed(shell);
        workspace::sync(shell, false);
        shell.color_extraction.finish_apply();
        if shell.shape_authoring.candidate().is_none() {
            shell.pending_insert_stage_id = None;
        }
        return;
    }
    shell.unsaved_changes = true;
    workspace::sync(shell, true);
}

pub(super) fn complete_pending_insert(shell: &mut Shell) {
    let Some(stage_id) = shell.pending_insert_stage_id.clone() else {
        return;
    };
    let exists = shell
        .edit_form
        .as_ref()
        .is_some_and(|form| form.stages.iter().any(|stage| stage.stage_id == stage_id));
    if exists {
        shell.stage_selection.select(stage_id);
        shell.workspace.new_stage = false;
        shell.workspace.extraction_note = None;
        shell.workspace.candidate_expired = false;
        shell.workspace.close_candidate();
        shell.pending_insert_stage_id = None;
        shell.selected_new_operator = None;
        shell.new_stage_editor = None;
        shell.color_extraction.cancel();
        shell.shape_authoring.cancel();
        shell.roi_selection.cancel();
    }
}

pub(super) fn shape_confirmation_request(
    draft: &crate::app_controller::snapshot::DraftConfigSnapshot,
    candidate: &crate::application::authoring::ShapeTemplateCandidate,
    form: &ShapeTemplateMatchForm,
    display_name: &str,
) -> Result<EditRequest, ()> {
    let values = if let Some(stage_id) = candidate.token().stage_id() {
        if !edit::stages(draft, Some(candidate.channel_id()))
            .iter()
            .any(|stage| &stage.stage_id == stage_id)
        {
            return Err(());
        }
        match draft.editors.get(stage_id) {
            Some(EditorValues::Shape(values, _)) => *values,
            _ => return Err(()),
        }
    } else {
        form.edit_values().map_err(|_| ())?
    };
    if form.extraction_values().ok() != Some((candidate.search_roi, candidate.preprocessing)) {
        return Err(());
    }
    let stage_id = candidate.token().stage_id().cloned().unwrap_or_else(|| {
        operator_editor::generate_stage_id_for(draft, candidate.token().operator_id().as_str())
    });
    Ok(EditRequest::ConfirmShape {
        channel_id: candidate.channel_id().clone(),
        token: candidate.token().clone(),
        stage_id,
        display_name: display_name.into(),
        values,
    })
}

pub(super) fn cancel_candidate_task(
    shell: &Shell,
    token: Option<crate::application::authoring::AuthoringToken>,
) -> Task<Message> {
    let Some(runtime) = &shell.started else {
        return Task::none();
    };
    let Some(token) = token else {
        return Task::none();
    };
    let client = runtime.client.clone();
    Task::perform(
        async move {
            client
                .cancel_authoring(crate::application::authoring::CancelAuthoring::new(token))
                .await;
        },
        |()| Message::Refresh,
    )
}

fn stage_operator_name(shell: &Shell, stage_id: &StageId) -> String {
    shell
        .started
        .as_ref()
        .and_then(|runtime| stage_operator_id(&runtime.snapshot.screen, stage_id))
        .unwrap_or_default()
}

fn stage_operator_id(screen: &Screen, stage_id: &StageId) -> Option<String> {
    let Screen::Edit(screen) = screen else {
        return None;
    };
    screen
        .draft
        .channels
        .iter()
        .flat_map(|channel| &channel.stages)
        .find(|stage| stage.stage_id == *stage_id)
        .map(|stage| stage.operator_id.as_str().to_owned())
}

pub(super) fn submit_delete(shell: &mut Shell, request: EditRequest) -> Task<Message> {
    update_flows(shell, Message::SubmitMutation(request))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_operator_lookup_uses_the_requested_stage_identity() {
        let requested = StageId::new("requested").unwrap();
        let other = StageId::new("other").unwrap();
        let screen = Screen::Edit(crate::app_controller::snapshot::EditScreenSnapshot {
            mode_session_id: crate::domain::id::ModeSessionIdGenerator::new().next(),
            config_path: std::path::PathBuf::new(),
            draft: crate::app_controller::snapshot::DraftConfigSnapshot {
                draft_content_id: Default::default(),
                draft_version: 0,
                scheme_id: crate::domain::id::SchemeId::new("scheme").unwrap(),
                revision: 0,
                name: String::new(),
                channels: test_channels(vec![
                    crate::scheme::StageConfig {
                        stage_id: other,
                        display_name: String::new(),
                        operator_id: crate::domain::id::OperatorId::new("first_operator").unwrap(),
                        enabled: true,
                        parameters: crate::scheme::ParameterValue::Null,
                    },
                    crate::scheme::StageConfig {
                        stage_id: requested.clone(),
                        display_name: String::new(),
                        operator_id: crate::domain::id::OperatorId::new("requested_operator")
                            .unwrap(),
                        enabled: true,
                        parameters: crate::scheme::ParameterValue::Null,
                    },
                ]),
                editors: Default::default(),
                decision_rule: crate::scheme::DecisionRule::AlwaysPass,
            },
            latest_accepted: None,
            presentation_source: None,
            presentation: None,
        });

        assert_eq!(
            stage_operator_id(&screen, &requested).as_deref(),
            Some("requested_operator")
        );
        assert_eq!(
            stage_operator_id(&screen, &StageId::new("missing").unwrap()),
            None
        );
    }
}
