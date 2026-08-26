//! Local ROI and leave-confirmation message handling.

use super::*;

#[allow(clippy::result_large_err)] // StageConfig is intentionally an indivisible message payload.
pub fn handle(shell: &mut Shell, message: Message) -> Result<Task<Message>, Message> {
    match message {
        Message::RoiPressed(point) => Ok(roi_pressed(shell, point)),
        Message::RoiMoved(point) => {
            if let roi::RoiSelection::Dragging { current, .. } = &mut shell.roi_selection {
                *current = point;
            }
            Ok(Task::none())
        }
        Message::RoiReleased(point) => Ok(roi_released(shell, point)),
        Message::LeaveSave => Ok(leave::save_and_continue(shell)),
        Message::LeaveDiscard => Ok(leave::discard_and_continue(shell)),
        Message::LeaveCancel => {
            leave::cancel(shell);
            Ok(Task::none())
        }
        other => Err(other),
    }
}

fn roi_pressed(shell: &mut Shell, point: iced::Point) -> Task<Message> {
    if shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.color_extraction.is_busy()
        || shell.leave_state.is_some()
        || shell.preview.is_none()
        || !matches!(shell.roi_selection, roi::RoiSelection::Idle)
    {
        return Task::none();
    }
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    let Some(stage_id) = shell.stage_selection.selected().cloned() else {
        return Task::none();
    };
    if !screen
        .draft
        .stages
        .iter()
        .any(|stage| stage.stage_id == stage_id)
    {
        return Task::none();
    }
    shell.roi_selection = roi::RoiSelection::Dragging {
        mode_session_id: screen.mode_session_id,
        stage_id,
        start: point,
        current: point,
    };
    Task::none()
}

fn roi_released(shell: &mut Shell, point: Option<iced::Point>) -> Task<Message> {
    let selection = std::mem::take(&mut shell.roi_selection);
    let roi::RoiSelection::Dragging {
        mode_session_id,
        stage_id,
        start,
        ..
    } = selection
    else {
        return Task::none();
    };
    let Some(point) = point else {
        return Task::none();
    };
    let Some(pending_roi) = preview_geometry::drag_rect(start, point) else {
        return Task::none();
    };
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    if screen.mode_session_id != mode_session_id
        || shell.preview.is_none()
        || shell.stage_selection.selected() != Some(&stage_id)
        || shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.color_extraction.is_busy()
    {
        return Task::none();
    }
    let Some(stage) = shell
        .edit_form
        .as_ref()
        .and_then(|form| form.stages.iter().find(|stage| stage.stage_id == stage_id))
    else {
        return Task::none();
    };
    let Some(parameters) = stage.parameters.as_ref() else {
        shell.notice = Some("当前阶段不支持 ROI 框选".into());
        return Task::none();
    };
    let mutation = match parameters.replace_roi(stage_id.clone(), pending_roi) {
        Ok(mutation) => mutation,
        Err(error) => {
            shell.notice = Some(format!(
                "ROI 参数格式错误：{}",
                texts::form_error_text(&error)
            ));
            return Task::none();
        }
    };
    shell.roi_selection = roi::RoiSelection::Submitting {
        mode_session_id,
        stage_id,
        pending_roi,
    };
    update::update(shell, Message::SubmitMutation(mutation))
}
