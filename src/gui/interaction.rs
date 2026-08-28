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
    let selection_available = matches!(
        shell.roi_selection,
        roi::RoiSelection::Idle | roi::RoiSelection::LocalShapePending { .. }
    );
    if shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.color_extraction.is_busy()
        || shell.leave_state.is_some()
        || shell.preview.is_none()
        || !selection_available
    {
        return Task::none();
    }
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    let selected_shape = shell.stage_selection.selected().is_some_and(|selected| {
        screen.draft.stages.iter().any(|stage| {
            &stage.stage_id == selected
                && stage.operator_id.as_str() == shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID
        })
    });
    let new_stage_context = shell.shape_authoring.new_stage_context();
    let stage_id = if new_stage_context.is_some() {
        StageId::new("shape_new_roi").expect("static id")
    } else {
        let Some(stage_id) = shell.stage_selection.selected().cloned() else {
            return Task::none();
        };
        stage_id
    };
    if !shell.shape_authoring.is_active()
        && new_stage_context.is_none()
        && !screen
            .draft
            .stages
            .iter()
            .any(|stage| stage.stage_id == stage_id)
    {
        return Task::none();
    }
    let local_shape_source = if let Some((_, source_draft_version)) = new_stage_context {
        Some(roi::LocalShapeRoiSource::NewStage {
            source_draft_version,
        })
    } else if selected_shape {
        Some(roi::LocalShapeRoiSource::ExistingStage)
    } else {
        None
    };
    shell.roi_selection = roi::RoiSelection::Dragging {
        mode_session_id: screen.mode_session_id,
        stage_id,
        start: point,
        current: point,
        local_shape_source,
    };
    Task::none()
}

fn roi_released(shell: &mut Shell, point: Option<iced::Point>) -> Task<Message> {
    let selection = std::mem::take(&mut shell.roi_selection);
    let roi::RoiSelection::Dragging {
        mode_session_id,
        stage_id,
        start,
        local_shape_source,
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
    let selected_shape = screen.draft.stages.iter().any(|stage| {
        stage.stage_id == stage_id
            && stage.operator_id.as_str() == shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID
    });
    if screen.mode_session_id != mode_session_id
        || shell.preview.is_none()
        || ((selected_shape || !shell.shape_authoring.is_active())
            && shell.stage_selection.selected() != Some(&stage_id))
        || shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.color_extraction.is_busy()
    {
        return Task::none();
    }
    if apply_local_shape_roi(shell, selected_shape, pending_roi) {
        let preview_size = shell
            .preview_slot
            .frame()
            .map(|frame| (frame.image().width().get(), frame.image().height().get()));
        let Some(source) = local_shape_source else {
            return Task::none();
        };
        shell.roi_selection = roi::RoiSelection::LocalShapePending {
            mode_session_id,
            stage_id,
            pending_roi,
            preview_size,
            source,
        };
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

pub(super) fn apply_local_shape_roi(
    shell: &mut Shell,
    selected_shape: bool,
    pending_roi: preview_geometry::NormalizedRect,
) -> bool {
    if !shell.shape_authoring.is_active() && !selected_shape {
        return false;
    }
    shell.shape_form.search_roi_x = pending_roi.x.to_string();
    shell.shape_form.search_roi_y = pending_roi.y.to_string();
    shell.shape_form.search_roi_width = pending_roi.width.to_string();
    shell.shape_form.search_roi_height = pending_roi.height.to_string();
    shell.notice = Some("已记录本地搜索区域；草稿尚未修改，请点击提取".into());
    true
}
