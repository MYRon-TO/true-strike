use super::*;

use super::texts::{
    enter_edit_response_text, enter_response_text, extract_color_response_text, form_error_text,
    inspection_response_text, save_response_text, shape_extraction_response_text,
    test_response_text, validate_response_text,
};

mod update_editing;
mod update_extraction;
mod update_flows;
pub(super) mod update_session;

use update_editing::update_editing;
use update_extraction::update_extraction;
use update_flows::update_flows;
use update_session::update_session;

pub(super) fn update(shell: &mut Shell, message: Message) -> Task<Message> {
    if !shutdown::allows_message(shell.shutdown, &message) {
        return Task::none();
    }
    let message = match interaction::handle(shell, message) {
        Ok(task) => return task,
        Err(message) => message,
    };
    if shell.color_extraction.is_busy()
        && matches!(
            message,
            Message::EditName(_)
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
                | Message::SubmitDecisionRule
        )
    {
        return Task::none();
    }
    if (shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.shape_authoring.is_busy())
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
                | Message::SubmitDecisionRule
        )
    {
        return Task::none();
    }

    match message {
        Message::RoiPressed(_)
        | Message::RoiMoved(_)
        | Message::RoiReleased(_)
        | Message::LeaveSave
        | Message::LeaveDiscard
        | Message::LeaveCancel => {
            unreachable!("local interaction messages are handled before command dispatch")
        }
        Message::Start
        | Message::Started(_)
        | Message::Refresh
        | Message::Exit
        | Message::WindowClose
        | Message::ShutdownFinished(_)
        | Message::ChooseFile
        | Message::FileChosen(_)
        | Message::EnumerateCameras
        | Message::CamerasEnumerated(_)
        | Message::SelectCamera(_)
        | Message::EnterEdit
        | Message::EnteredEdit(_)
        | Message::SelectStage(_) => update_session(shell, message),
        Message::ExtractColorTarget
        | Message::ExtractNewColorTarget
        | Message::ColorTargetExtracted(_)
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
        | Message::SelectExpressionStage(_)
        | Message::SelectExpressionField(_)
        | Message::SetComparisonOperator(_)
        | Message::SubmitDecisionRule => update_editing(shell, message),
        Message::SubmitMutation(_)
        | Message::Modified(_)
        | Message::ValidateDraft
        | Message::Validated(_)
        | Message::SaveDraft
        | Message::Saved(_)
        | Message::StartTestInspection
        | Message::TestInspectionStarted(_)
        | Message::EnterProduction
        | Message::Entered(_)
        | Message::StartInspection
        | Message::InspectionStarted(_)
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
    Task::perform(operation(runtime.client.clone()), |message| message)
}

fn finish_modify(shell: &mut Shell, succeeded: bool, notice: Option<String>) {
    shell.command_in_flight = false;
    shell.modify_observation = None;
    shell.edit_error = None;
    if succeeded {
        shell.color_extraction.finish_apply();
        shell.roi_selection.cancel();
        shell.unsaved_changes = true;
    }
    shell.notice = notice;
    if let Some(runtime) = shell.started.as_ref()
        && let Screen::Edit(screen) = &runtime.snapshot.screen
    {
        shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
        shell.selected_expression_path.clear();
    }
    if succeeded {
        complete_pending_insert(shell);
    }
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
        shell.pending_insert_stage_id = None;
        shell.selected_new_operator = None;
        shell.new_stage_editor = None;
        shell.color_extraction.cancel();
        shell.shape_authoring.cancel();
        shell.roi_selection.cancel();
    }
}

pub(super) fn new_candidate_parameters(
    candidate: &crate::app_controller::message::ShapeTemplateCandidate,
    form: &ShapeTemplateMatchForm,
) -> Result<crate::scheme::ParameterValue, ()> {
    let mut values = form.authoring_values().map_err(|_| ())?;
    let candidate_thresholds = crate::shape::preprocess::EdgeThresholds {
        low: candidate.preprocessing.low_threshold,
        high: candidate.preprocessing.high_threshold,
    };
    if values.search_roi != candidate.search_roi || values.thresholds != candidate_thresholds {
        return Err(());
    }
    values.search_roi = candidate.search_roi;
    values.thresholds = candidate_thresholds;
    crate::scheme::operators::shape_template_match::authoring::build_new_parameters(
        &candidate.template,
        values,
    )
    .map_err(|_| ())
}

pub(super) fn candidate_mutation(
    draft: &crate::app_controller::snapshot::DraftConfigSnapshot,
    candidate: &crate::app_controller::message::ShapeTemplateCandidate,
    form: &ShapeTemplateMatchForm,
    display_name: &str,
) -> Result<DraftMutation, ()> {
    if let Some(stage_id) = candidate.optional_source_stage_id.clone() {
        let stage = draft
            .stages
            .iter()
            .find(|stage| {
                stage.stage_id == stage_id
                    && stage.operator_id.as_str()
                        == shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID
            })
            .ok_or(())?;
        let parameters =
            crate::scheme::operators::shape_template_match::authoring::replace_extracted_template(
                &stage.parameters,
                candidate.search_roi,
                crate::shape::preprocess::EdgeThresholds {
                    low: candidate.preprocessing.low_threshold,
                    high: candidate.preprocessing.high_threshold,
                },
                &candidate.template,
            )
            .map_err(|_| ())?;
        Ok(DraftMutation::ReplaceStageParameters {
            stage_id,
            parameters,
        })
    } else {
        let parameters = new_candidate_parameters(candidate, form)?;
        operator_editor::insert_stage_mutation(
            draft,
            operator_editor::StageInsertRequest {
                kind: operator_editor::OperatorEditorKind::ShapeTemplateMatch,
                display_name: display_name.into(),
                parameters,
                before_stage_id: None,
            },
        )
        .map_err(|_| ())
    }
}

pub(super) fn ordinary_shape_mutation(
    stage: &crate::scheme::StageConfig,
    form: &ShapeTemplateMatchForm,
) -> Result<DraftMutation, ()> {
    if stage.operator_id.as_str() != shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID {
        return Err(());
    }
    let values = form.authoring_values().map_err(|_| ())?;
    let parameters = crate::scheme::operators::shape_template_match::authoring::edit_parameters(
        &stage.parameters,
        values,
    )
    .map_err(|_| ())?;
    Ok(DraftMutation::ReplaceStageParameters {
        stage_id: stage.stage_id.clone(),
        parameters,
    })
}
