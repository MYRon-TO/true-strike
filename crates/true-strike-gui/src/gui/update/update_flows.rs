use super::*;

fn focus_error(shell: &mut Shell, location: &crate::scheme::ConfigLocation, message: String) {
    use crate::scheme::{ConfigLocation, DecisionRuleLocation, ExpressionPathSegment};
    let Some(screen) = shell
        .started
        .as_ref()
        .and_then(|r| color_extraction::edit_screen(&r.snapshot.screen))
    else {
        return;
    };
    if !workspace::dirty(shell).contains(&workspace::Unit::Decision)
        && let ConfigLocation::DecisionRule(DecisionRuleLocation::Expression(path)) = location
    {
        shell.selected_expression_path = path
            .segments
            .iter()
            .filter_map(|segment| match segment {
                ExpressionPathSegment::Left | ExpressionPathSegment::Operand => Some(0),
                ExpressionPathSegment::Right => Some(1),
                ExpressionPathSegment::OperandAt(index) => usize::try_from(*index).ok(),
                _ => None,
            })
            .collect();
    }
    let index = match location {
        ConfigLocation::Channel { index, .. } => Some(*index),
        ConfigLocation::Stage { channel_index, .. } => Some(*channel_index),
        _ => None,
    };
    if shell.devices.pairing.is_none()
        && !shell.workspace.processing()
        && shell.leave_state.is_none()
        && !workspace::dirty(shell)
            .iter()
            .any(|u| !matches!(u, workspace::Unit::Decision | workspace::Unit::Name))
        && let Some(channel) = index
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| screen.draft.channels.get(i))
    {
        let stage = match location {
            ConfigLocation::Stage { index, .. } => usize::try_from(*index)
                .ok()
                .and_then(|i| channel.stages.get(i))
                .map(|s| s.stage_id.clone()),
            _ => None,
        };
        channels::select(shell, channel.channel_id.clone());
        if let Some(id) = stage
            && shell.stage_selection.selected() != Some(&id)
        {
            let _ = update(shell, Message::SelectStage(id));
        }
    }
    shell.feedback.validation_problem(location);
    shell.edit_error = Some(EditError {
        target: edit::error_target(location),
        message,
    });
}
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
            shell.devices.reset_error();
            shell.workspace.submitting = Some(mutation.clone());
            shell.modify_observation = Some(ModifyObservation::start());
            let session = shell.edit_session_id;
            let expected = form.source_version;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.edit_draft(expected, mutation).await },
                move |response| edit_reply(session, Message::Modified(response)),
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
                    if shell.devices.pairing.is_some() {
                        shell.devices.error = Some(error.clone());
                    }
                    finish_modify(shell, false, Some(error.clone()));
                    if let ModifyDraftResponse::ConfigInvalid { location, .. } = &response {
                        focus_error(shell, location, error);
                    }
                }
            }
            Task::none()
        }
        Message::ValidateDraft => command_task(shell, |client| async move {
            Message::Validated(client.validate_draft().await)
        }),
        Message::Validated(response) => {
            shell.command_in_flight = false;
            let message = validate_response_text(&response);
            shell.notice = Some(message.clone());
            if let ValidateDraftResponse::ConfigInvalid { location, .. } = &response {
                focus_error(shell, location, message);
            } else if matches!(response, ValidateDraftResponse::DraftValid) {
                shell.edit_error = None;
            }
            Task::none()
        }
        Message::SaveDraft => command_task(shell, |client| async move {
            Message::Saved(client.save_draft().await)
        }),
        Message::Saved(response) => {
            let message = save_response_text(&response);
            shell.notice = Some(message.clone());
            let continuation = leave::observe_save(shell, &response);
            if matches!(shell.leave_state, Some(LeaveState::Confirming(_))) {
                shell.leave_save_error = shell.notice.clone();
            }
            let _ = refresh::latest_values(shell);
            if let SaveDraftResponse::ConfigInvalid { location, .. } = &response {
                focus_error(shell, location, message);
            }
            continuation.unwrap_or_else(Task::none)
        }
        Message::StartTestInspection(scope) => {
            let Some(Screen::Edit(edit)) = shell.started.as_ref().map(|r| &r.snapshot.screen)
            else {
                return Task::none();
            };
            if shell.command_in_flight
                || shell.modify_observation.is_some()
                || matches!(&scope,InspectionScope::Channel(id) if shell.edit_channel.as_ref()!=Some(id))
            {
                return Task::none();
            }
            let key = shell.begin_inspection(edit.mode_session_id, scope.clone());
            command_task(shell, move |client| async move {
                Message::TestInspectionStarted(key, client.start_test_inspection(scope).await)
            })
        }
        Message::TestInspectionStarted(key, response) => {
            let result = match &response {
                StartTestInspectionResponse::InspectionAccepted(metadata) => Ok(metadata),
                _ => Err(test_response_text(&response)),
            };
            if !shell.inspection_reply(key, result.clone()) {
                return Task::none();
            }
            if matches!(
                response,
                StartTestInspectionResponse::NoFrame(_)
                    | StartTestInspectionResponse::CameraUnavailable(_)
            ) && let Err(reason) = &result
            {
                shell.feedback.acquisition_problem(reason.clone());
            }
            if let StartTestInspectionResponse::ConfigInvalid { location, .. } = &response
                && let Err(message) = result
            {
                // A late test reply must not move the editor to the failing object.
                shell.feedback.validation_problem(location);
                shell.edit_error = Some(EditError {
                    target: edit::error_target(location),
                    message,
                });
            }
            Task::none()
        }
        Message::StartInspection => {
            let Some(Screen::Production(production)) =
                shell.started.as_ref().map(|r| &r.snapshot.screen)
            else {
                return Task::none();
            };
            if shell.command_in_flight || shell.modify_observation.is_some() {
                return Task::none();
            }
            let key =
                shell.begin_inspection(production.mode_session_id, InspectionScope::Workpiece);
            command_task(shell, move |client| async move {
                Message::InspectionStarted(key, client.start_production_inspection().await)
            })
        }
        Message::InspectionStarted(key, response) => {
            let result = match &response {
                StartProductionInspectionResponse::InspectionAccepted(metadata) => Ok(metadata),
                _ => Err(inspection_response_text(&response)),
            };
            shell.inspection_reply(key, result);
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
            shell.clear_images();
            let _ = refresh::latest_values(shell);
            Task::none()
        }
        Message::ReturnedHome(ReturnHomeResponse::ShuttingDown) => Task::none(),
        _ => unreachable!("message dispatched to the wrong update category"),
    }
}
