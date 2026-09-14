use super::roi::LocalRoiSource;
use super::*;

pub(super) fn latest_values(shell: &mut Shell) -> Task<Message> {
    shell.result_flash.expire(std::time::Instant::now());
    let Some(runtime) = shell.started.as_mut() else {
        return Task::none();
    };
    if runtime.snapshots.has_changed().unwrap_or(false) {
        runtime.snapshot = runtime.snapshots.borrow_and_update().clone();
        shell.stage_selection.reconcile(&runtime.snapshot.screen);
        if shell.pending_insert_stage_id.as_ref() == shell.stage_selection.selected()
            && shell
                .modify_observation
                .as_ref()
                .is_some_and(|observation| !observation.is_complete())
        {
            shell.stage_selection.clear_selected();
        }
        if !matches!(runtime.snapshot.screen, Screen::Home) {
            shell.camera_devices.clear();
            shell.camera_device_id = None;
            shell.home_camera_state = HomeCameraState::Unselected;
            shell.home_open_target = None;
        }
        if let Screen::Edit(screen) = &runtime.snapshot.screen
            && let Some(stage_id) = shell
                .shape_authoring
                .observe_snapshot(screen.draft.draft_version)
        {
            shell.stage_selection.select(stage_id);
        }
        let new_color_stage =
            shell.new_stage_editor == Some(operator_editor::OperatorEditorKind::ColorMeanMatch);
        shell.color_extraction.reconcile(
            color_extraction::edit_screen(&runtime.snapshot.screen),
            shell.stage_selection.selected(),
            new_color_stage,
        );
        let preview_size = shell
            .preview_slot
            .frame()
            .map(|frame| (frame.image().width().get(), frame.image().height().get()));
        shell.shape_authoring.reconcile(
            color_extraction::edit_screen(&runtime.snapshot.screen),
            shell.stage_selection.selected(),
            preview_size,
        );
        match &runtime.snapshot.screen {
            Screen::Edit(screen) => {
                if shell.edit_session_id != Some(screen.mode_session_id) {
                    shell.color_extraction = ColorExtractionState::Idle;
                    shell.shape_authoring.clear();
                    shell.new_stage_editor = None;
                    shell.shape_form_provenance = None;
                    shell.edit_session_id = Some(screen.mode_session_id);
                    shell.unsaved_changes = false;
                    shell.leave_state = None;
                    shell.roi_selection.cancel();
                    shell.edit_error = None;
                }
                let stale_roi = roi_selection_stale(
                    &shell.roi_selection,
                    screen,
                    shell.stage_selection.selected(),
                    preview_size,
                );
                if stale_roi {
                    shell.roi_selection.cancel();
                }
            }
            _ => {
                shell.edit_session_id = None;
                shell.unsaved_changes = false;
                shell.leave_state = None;
                shell.roi_selection.cancel();
                shell.shape_authoring.clear();
                shell.shape_form = ShapeTemplateMatchForm::default();
                shell.shape_display_name = operator_editor::OperatorEditorKind::ShapeTemplateMatch
                    .default_display_name()
                    .into();
                shell.shape_form_provenance = None;
            }
        }
        if runtime.snapshot.lifecycle != ApplicationLifecycle::Running {
            let lifecycle = runtime.snapshot.lifecycle;
            return shutdown::observe_lifecycle(shell, lifecycle);
        }
        shell.presentation = match &runtime.snapshot.screen {
            Screen::Edit(screen) => screen
                .presentation
                .as_deref()
                .map(frames::presentation_image),
            Screen::Production(screen) => screen
                .presentation
                .as_deref()
                .map(frames::presentation_image),
            _ => None,
        };
        let presentation = match &runtime.snapshot.screen {
            Screen::Edit(screen) => screen.presentation.clone(),
            Screen::Production(screen) => screen.presentation.clone(),
            Screen::Home | Screen::Unavailable => {
                shell.result_flash.clear();
                None
            }
        };
        shell
            .result_flash
            .observe(presentation.as_deref(), std::time::Instant::now());
        if let Screen::Edit(screen) = &runtime.snapshot.screen {
            if let Some(observation) = shell.modify_observation.as_mut() {
                observation.observe_snapshot(screen.draft.draft_version);
                if observation.is_complete() {
                    shell.command_in_flight = false;
                    shell.modify_observation = None;
                    shell.color_extraction.finish_apply();
                    shell.roi_selection.cancel();
                    shell.unsaved_changes = true;
                    shell.notice = Some("草稿修改成功".into());
                    shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
                    shell.edit_error = None;
                    shell.selected_expression_path.clear();
                    if let Some(stage_id) = shell.pending_insert_stage_id.clone()
                        && screen
                            .draft
                            .stages
                            .iter()
                            .any(|stage| stage.stage_id == stage_id)
                    {
                        shell.stage_selection.select(stage_id);
                        shell.pending_insert_stage_id = None;
                        shell.selected_new_operator = None;
                        shell.new_stage_editor = None;
                        shell.color_extraction.cancel();
                        shell.shape_authoring.cancel();
                    }
                }
            } else if shell
                .edit_form
                .as_ref()
                .is_none_or(|form| form.source_version != screen.draft.draft_version)
            {
                shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
                shell.edit_error = None;
                shell.selected_expression_path.clear();
            }
        } else {
            shell.edit_form = None;
            shell.edit_error = None;
            shell.selected_expression_path.clear();
        }
        if let Screen::Edit(screen) = &runtime.snapshot.screen {
            sync_shape_form_from_snapshot(
                &mut shell.shape_form,
                &mut shell.shape_display_name,
                &mut shell.shape_form_provenance,
                shell.new_stage_editor,
                shell.stage_selection.selected(),
                screen,
            );
        }
    }
    match shell.preview_slot.refresh(runtime.latest_frame.latest()) {
        PreviewFrameRefresh::Replaced => {
            shell.preview = shell
                .preview_slot
                .frame()
                .map(|frame| frames::preview_frame_image(frame));
            let current_size = shell
                .preview_slot
                .frame()
                .map(|frame| (frame.image().width().get(), frame.image().height().get()));
            if matches!(
                shell.roi_selection,
                RoiSelection::LocalPending {
                    preview_size: Some(source_size),
                    ..
                } if current_size != Some(source_size)
            ) {
                shell.roi_selection.cancel();
            }
        }
        PreviewFrameRefresh::Cleared => {
            shell.preview = None;
            shell.roi_selection.cancel();
        }
        PreviewFrameRefresh::Reused => {}
    }
    Task::none()
}

pub(super) fn roi_selection_stale(
    selection: &RoiSelection,
    screen: &EditScreenSnapshot,
    selected: Option<&StageId>,
    preview_size: Option<(u32, u32)>,
) -> bool {
    match selection {
        RoiSelection::Dragging {
            mode_session_id,
            stage_id,
            local_source,
            ..
        } => {
            *mode_session_id != screen.mode_session_id
                || match local_source {
                    Some(
                        LocalRoiSource::NewColor {
                            source_draft_version,
                        }
                        | LocalRoiSource::NewShape {
                            source_draft_version,
                        },
                    ) => *source_draft_version != screen.draft.draft_version,
                    _ => selected != Some(stage_id),
                }
        }
        RoiSelection::LocalPending {
            mode_session_id,
            stage_id,
            preview_size: source_size,
            source,
            ..
        } => {
            *mode_session_id != screen.mode_session_id
                || match source {
                    LocalRoiSource::NewColor {
                        source_draft_version,
                    }
                    | LocalRoiSource::NewShape {
                        source_draft_version,
                    } => *source_draft_version != screen.draft.draft_version,
                    LocalRoiSource::ExistingColor | LocalRoiSource::ExistingShape => {
                        selected != Some(stage_id)
                    }
                }
                || source_size.is_some_and(|source_size| preview_size != Some(source_size))
        }
        RoiSelection::Idle => false,
    }
}

pub(super) fn sync_shape_form_from_snapshot(
    shape_form: &mut ShapeTemplateMatchForm,
    shape_display_name: &mut String,
    provenance: &mut Option<ShapeFormProvenance>,
    new_stage_editor: Option<operator_editor::OperatorEditorKind>,
    selected: Option<&StageId>,
    screen: &EditScreenSnapshot,
) {
    if new_stage_editor == Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch) {
        return;
    }
    let Some(selected) = selected else {
        *provenance = None;
        return;
    };
    let Some(stage) = screen.draft.stages.iter().find(|stage| {
        &stage.stage_id == selected
            && matches!(
                screen.draft.editors.get(&stage.stage_id),
                Some(EditorValues::Shape(..))
            )
    }) else {
        *provenance = None;
        return;
    };
    let next = ShapeFormProvenance {
        mode_session_id: screen.mode_session_id,
        stage_id: stage.stage_id.clone(),
        draft_version: screen.draft.draft_version,
    };
    if provenance.as_ref() == Some(&next) {
        return;
    }
    if let Some(EditorValues::Shape(values, _)) = screen.draft.editors.get(&stage.stage_id) {
        *shape_form = ShapeTemplateMatchForm::from_values(values);
        *shape_display_name = stage.display_name.clone();
        *provenance = Some(next);
    }
}
