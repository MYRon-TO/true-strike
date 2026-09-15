use super::*;

pub(super) fn update_flows(shell: &mut Shell, message: Message) -> Task<Message> {
    match message {
        Message::SubmitMutation(mutation) => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            if shell.modify_observation.is_some()
                || shell.command_in_flight
                || matches!(
                    shell.color_extraction,
                    ColorExtractionState::Extracting { .. }
                )
                || (shell.shape_authoring.is_busy() && shell.shape_authoring.candidate().is_none())
            {
                return Task::none();
            }
            shell.command_in_flight = true;
            shell.modify_observation = Some(ModifyObservation::start());
            let expected = form.source_version;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.edit_draft(expected, mutation).await },
                Message::Modified,
            )
        }
        Message::Modified(response) => {
            if matches!(
                shell.shape_authoring.observe_modify_response(&response),
                ModifyOutcome::PendingOrComplete(true)
            ) && let Some(Screen::Edit(screen)) = shell
                .started
                .as_ref()
                .map(|runtime| &runtime.snapshot.screen)
                && let Some(stage_id) = shell
                    .shape_authoring
                    .observe_snapshot(screen.draft.draft_version)
            {
                shell.stage_selection.select(stage_id);
            }
            let error_target = match &response {
                ModifyDraftResponse::ConfigInvalid { location, .. } => {
                    Some(edit::error_target(location))
                }
                _ => None,
            };
            let Some(observation) = shell.modify_observation.as_mut() else {
                return Task::none();
            };
            match observation.observe_response(&response) {
                ModifyOutcome::PendingOrComplete(true) => {
                    finish_modify(shell, true, Some("草稿修改成功".into()))
                }
                ModifyOutcome::PendingOrComplete(false) => {
                    shell.notice = Some("已收到修改响应，正在等待草稿更新".into());
                }
                ModifyOutcome::Failed(error) => {
                    finish_modify(shell, false, Some(error.clone()));
                    shell.edit_error = error_target.map(|target| EditError {
                        target,
                        message: error,
                    });
                }
            }
            Task::none()
        }
        Message::ValidateDraft => command_task(shell, |client| async move {
            Message::Validated(client.validate_draft().await)
        }),
        Message::Validated(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(validate_response_text(&response));
            Task::none()
        }
        Message::SaveDraft => command_task(shell, |client| async move {
            Message::Saved(client.save_draft().await)
        }),
        Message::Saved(response) => {
            shell.notice = Some(save_response_text(&response));
            let continuation = leave::observe_save(shell, &response);
            let _ = refresh::latest_values(shell);
            continuation.unwrap_or_else(Task::none)
        }
        Message::StartTestInspection => command_task(shell, |client| async move {
            Message::TestInspectionStarted(client.start_test_inspection().await)
        }),
        Message::TestInspectionStarted(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(test_response_text(&response));
            Task::none()
        }
        Message::EnterProduction => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(path) = shell.candidate_path.clone() else {
                return Task::none();
            };
            let Some(camera_device_id) = shell.camera_device_id.clone() else {
                shell.notice = Some("请先选择摄像头".into());
                return Task::none();
            };
            shell.command_in_flight = true;
            shell.home_camera_state = HomeCameraState::Opening;
            shell.home_open_target = Some(HomeOpenTarget::Production);
            shell.notice = None;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.enter_production_mode(path, camera_device_id).await },
                Message::Entered,
            )
        }
        Message::Entered(response) => {
            if !matches!(shell.home_camera_state, HomeCameraState::Opening)
                || shell.home_open_target != Some(HomeOpenTarget::Production)
            {
                return Task::none();
            }
            shell.command_in_flight = false;
            shell.home_open_target = None;
            shell.edit_error = None;
            shell.notice = Some(enter_response_text(&response));
            if matches!(
                response,
                EnterProductionModeResponse::EnteredProductionMode(_)
            ) {
                shell.home_camera_state = HomeCameraState::Connected;
                shell.camera_devices.clear();
                shell.camera_device_id = None;
                shell.notice = None;
            } else {
                shell.home_camera_state = HomeCameraState::Failed;
            }
            Task::none()
        }
        Message::StartInspection => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            if shell.command_in_flight || !matches!(&runtime.snapshot.screen, Screen::Production(_))
            {
                return Task::none();
            }
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.start_production_inspection().await },
                Message::InspectionStarted,
            )
        }
        Message::InspectionStarted(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(inspection_response_text(&response));
            Task::none()
        }
        Message::ReturnHome => leave::request(shell, leave::LeaveIntent::ReturnHome),
        Message::ReturnedHome(ReturnHomeResponse::ReturnedHome) => {
            shell.command_in_flight = false;
            shell.modify_observation = None;
            shell.edit_error = None;
            shell.roi_selection.cancel();
            shell.unsaved_changes = false;
            shell.edit_session_id = None;
            shell.leave_state = None;
            shell.edit_form = None;
            shell.selected_expression_path.clear();
            shell.stage_selection.clear();
            shell.color_extraction = ColorExtractionState::Idle;
            shell.insert_form = ColorMeanMatchForm::default();
            shell.new_stage_editor = None;
            shell.selected_new_operator = None;
            shell.pending_insert_stage_id = None;
            shell.shape_authoring.clear();
            shell.shape_form = ShapeTemplateMatchForm::default();
            shell.shape_display_name = operator_editor::OperatorEditorKind::ShapeTemplateMatch
                .default_display_name()
                .into();
            shell.shape_form_provenance = None;
            update_session::clear_home_camera(shell);
            shell.notice = None;
            shell.presentation = None;
            shell.result_flash.clear();
            shell.preview_slot.refresh(None);
            shell.preview = None;
            Task::none()
        }
        Message::ReturnedHome(ReturnHomeResponse::ShuttingDown) => Task::none(),
        _ => unreachable!("message dispatched to the wrong update category"),
    }
}
