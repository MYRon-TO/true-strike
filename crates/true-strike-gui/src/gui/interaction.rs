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
        roi::RoiSelection::Idle | roi::RoiSelection::LocalPending { .. }
    );
    if shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.color_extraction.is_busy()
        || shell.leave_state.is_some()
        || shell
            .workspace
            .live
            .as_ref()
            .is_some_and(|id| Some(id) != shell.edit_channel.as_ref())
        || shell.edit_preview().is_none()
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
    let Some(channel) = screen
        .draft
        .channels
        .iter()
        .find(|c| Some(&c.channel_id) == shell.edit_channel.as_ref())
    else {
        return Task::none();
    };
    let selected_kind = shell
        .stage_selection
        .selected()
        .and_then(|selected| {
            channel
                .stages
                .iter()
                .find(|stage| &stage.stage_id == selected)
        })
        .and_then(|stage| {
            operator_editor::OperatorEditorKind::from_catalog(
                &runtime._editor_catalog,
                &stage.operator_id,
            )
        });
    let new_shape_context = shell.shape_authoring.new_stage_context();
    let new_color_context = (shell.new_stage_editor
        == Some(operator_editor::OperatorEditorKind::ColorMeanMatch))
    .then_some(screen.draft.draft_version);
    let stage_id = if new_color_context.is_some() {
        StageId::new("color_new_roi").expect("static id")
    } else if new_shape_context.is_some() {
        StageId::new("shape_new_roi").expect("static id")
    } else {
        let Some(stage_id) = shell.stage_selection.selected().cloned() else {
            return Task::none();
        };
        stage_id
    };
    if new_color_context.is_none()
        && new_shape_context.is_none()
        && !channel
            .stages
            .iter()
            .any(|stage| stage.stage_id == stage_id)
    {
        return Task::none();
    }
    let local_source = if let Some(source_draft_version) = new_color_context {
        Some(roi::LocalRoiSource::NewColor {
            source_draft_version,
        })
    } else if let Some((_, source_draft_version)) = new_shape_context {
        Some(roi::LocalRoiSource::NewShape {
            source_draft_version,
        })
    } else {
        match selected_kind {
            Some(operator_editor::OperatorEditorKind::ColorMeanMatch) => {
                Some(roi::LocalRoiSource::ExistingColor)
            }
            Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch) => {
                Some(roi::LocalRoiSource::ExistingShape)
            }
            None => None,
        }
    };
    shell.roi_selection = roi::RoiSelection::Dragging {
        channel_id: channel.channel_id.clone(),
        mode_session_id: screen.mode_session_id,
        stage_id,
        start: point,
        current: point,
        local_source,
    };
    Task::none()
}

fn roi_released(shell: &mut Shell, point: Option<iced::Point>) -> Task<Message> {
    let selection = std::mem::take(&mut shell.roi_selection);
    let roi::RoiSelection::Dragging {
        channel_id,
        mode_session_id,
        stage_id,
        start,
        local_source,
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
    let new_stage_source = matches!(
        local_source,
        Some(roi::LocalRoiSource::NewColor { .. } | roi::LocalRoiSource::NewShape { .. })
    );
    if shell.edit_channel.as_ref() != Some(&channel_id)
        || screen.mode_session_id != mode_session_id
        || shell
            .workspace
            .live
            .as_ref()
            .is_some_and(|id| Some(id) != shell.edit_channel.as_ref())
        || shell.edit_preview().is_none()
        || (!new_stage_source && shell.stage_selection.selected() != Some(&stage_id))
        || shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.color_extraction.is_busy()
    {
        return Task::none();
    }
    let Some(source) = local_source else {
        shell.notice = Some("当前阶段不支持 ROI 框选".into());
        return Task::none();
    };
    if !apply_local_roi(shell, source.clone(), pending_roi) {
        return Task::none();
    }
    let preview_size = shell
        .edit_preview()
        .and_then(frames::LivePreview::source_size);
    shell.roi_selection = roi::RoiSelection::LocalPending {
        channel_id,
        mode_session_id,
        stage_id,
        pending_roi,
        preview_size,
        source,
    };
    Task::none()
}

pub(super) fn apply_local_roi(
    shell: &mut Shell,
    source: roi::LocalRoiSource,
    pending_roi: preview_geometry::NormalizedRect,
) -> bool {
    match source {
        roi::LocalRoiSource::NewColor { .. } => {
            shell.insert_form.set_roi(pending_roi);
            shell.notice = Some("已更新新增颜色阶段的本地 ROI；草稿尚未修改".into());
        }
        roi::LocalRoiSource::ExistingColor => {
            let Some(stage_id) = shell.stage_selection.selected().cloned() else {
                return false;
            };
            let Some(form) = shell
                .edit_form
                .as_mut()
                .and_then(|form| {
                    form.stages
                        .iter_mut()
                        .find(|stage| stage.stage_id == stage_id)
                })
                .and_then(|stage| stage.parameters.as_mut())
            else {
                return false;
            };
            form.set_roi(pending_roi);
            shell.notice = Some("已更新本地 ROI；草稿尚未修改，请点击更新参数".into());
        }
        roi::LocalRoiSource::NewShape { .. } | roi::LocalRoiSource::ExistingShape => {
            shell.shape_form.set_roi(pending_roi);
            shell.notice = Some("已更新本地 ROI；草稿尚未修改，请点击提取或更新参数".into());
        }
    }
    true
}
