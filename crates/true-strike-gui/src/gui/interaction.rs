//! Local ROI and leave-confirmation message handling.

use super::*;

#[allow(clippy::result_large_err)] // StageConfig is intentionally an indivisible message payload.
pub fn handle(shell: &mut Shell, message: Message) -> Result<Task<Message>, Message> {
    match message {
        Message::RoiPressed(point, image) => Ok(roi_pressed(shell, point, image)),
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

pub(super) fn target(
    shell: &Shell,
    screen: &EditScreenSnapshot,
) -> Option<(StageId, roi::LocalRoiSource)> {
    use operator_editor::OperatorEditorKind::*;
    use roi::LocalRoiSource::*;
    if shell.workspace.source != observation::Source::Live
        || shell.workspace.live != shell.edit_channel
    {
        return None;
    }
    let channel = screen
        .draft
        .channels
        .iter()
        .find(|c| Some(&c.channel_id) == shell.edit_channel.as_ref())?;
    let source_draft_version = screen.draft.draft_version;
    if let Some(kind) = shell.new_stage_editor {
        if kind == ShapeTemplateMatch
            && shell
                .shape_authoring
                .new_stage_context()
                .is_some_and(|context| context != (screen.mode_session_id, source_draft_version))
        {
            return None;
        }
        return Some(match kind {
            ColorMeanMatch => (
                StageId::new("color_new_roi").expect("static id"),
                NewColor {
                    source_draft_version,
                },
            ),
            ShapeTemplateMatch => (
                StageId::new("shape_new_roi").expect("static id"),
                NewShape {
                    source_draft_version,
                },
            ),
        });
    }
    if shell.workspace.new_stage {
        return None;
    }
    let stage = channel
        .stages
        .iter()
        .find(|s| Some(&s.stage_id) == shell.stage_selection.selected())?;
    let source = match screen.draft.editors.get(&stage.stage_id)? {
        EditorValues::Color(_) => ExistingColor,
        EditorValues::Shape(..) => ExistingShape,
        EditorValues::Unsupported => return None,
    };
    Some((stage.stage_id.clone(), source))
}

pub(super) fn editable(shell: &Shell) -> bool {
    !operator_editor::editor_locked(shell)
        && shell.leave_state.is_none()
        && !shell.workspace.processing()
        && shell.edit_channel.as_ref().is_some_and(|id| {
            let camera = shell
                .started
                .as_ref()
                .and_then(|r| r.snapshot.camera_status.get(id));
            frames::live_image(&shell.previews, id, camera).is_some()
        })
}

fn roi_pressed(shell: &mut Shell, point: iced::Point, image: iced::Rectangle) -> Task<Message> {
    if !editable(shell) || shell.roi_selection.is_dragging() {
        return Task::none();
    }
    let Some(screen) = workspace::screen(shell) else {
        return Task::none();
    };
    let Some((stage_id, source)) = target(shell, screen) else {
        return Task::none();
    };
    shell.roi_selection = roi::RoiSelection::Dragging {
        channel_id: shell.edit_channel.clone().expect("edit target"),
        mode_session_id: screen.mode_session_id,
        stage_id,
        image,
        start: point,
        current: point,
        local_source: source,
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
    if shell.edit_channel.as_ref() != Some(&channel_id)
        || screen.mode_session_id != mode_session_id
        || !editable(shell)
        || target(shell, screen) != Some((stage_id.clone(), local_source.clone()))
    {
        return Task::none();
    }
    let source = local_source;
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
