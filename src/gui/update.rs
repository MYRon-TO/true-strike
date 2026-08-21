use super::*;

use super::frames::{presentation_image, preview_frame_image};
use super::texts::{
    enter_edit_response_text, enter_response_text, inspection_response_text, save_response_text,
    test_response_text, validate_response_text,
};

pub(super) fn update(shell: &mut Shell, message: Message) -> Task<Message> {
    match message {
        Message::Start => Task::perform(
            async {
                Arc::new(Mutex::new(Some(
                    crate::lifecycle::start_application().await,
                )))
            },
            Message::Started,
        ),
        Message::Started(started) => {
            let started = started
                .lock()
                .expect("startup result mutex poisoned")
                .take()
                .expect("startup result delivered more than once");
            let snapshot = started.snapshots.borrow().clone();
            shell.started = Some(GuiRuntime {
                client: started.client,
                snapshots: started.snapshots,
                latest_frame: started.latest_frame,
                snapshot,
                _runtime: started.runtime,
            });
            Task::none()
        }
        Message::Refresh => {
            refresh_latest_values(shell);
            Task::none()
        }
        Message::ChooseFile if !shell.dialog_open => {
            shell.dialog_open = true;
            Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .add_filter("JSON scheme", &["json"])
                        .pick_file()
                        .await
                        .map(|file| file.path().to_path_buf())
                },
                Message::FileChosen,
            )
        }
        Message::ChooseFile => Task::none(),
        Message::FileChosen(path) => {
            shell.dialog_open = false;
            if let Some(path) = path {
                shell.candidate_path = Some(path);
                shell.notice = None;
            }
            Task::none()
        }
        Message::EnterEdit => {
            let (Some(runtime), Some(path)) =
                (shell.started.as_ref(), shell.candidate_path.clone())
            else {
                return Task::none();
            };
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.enter_edit_mode(path).await },
                Message::EnteredEdit,
            )
        }
        Message::EnteredEdit(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(enter_edit_response_text(&response));
            refresh_latest_values(shell);
            Task::none()
        }
        Message::EditName(value) => {
            if let Some(form) = shell.edit_form.as_mut() {
                form.name = value;
            }
            Task::none()
        }
        Message::SubmitName => {
            let Some(mutation) = shell
                .edit_form
                .as_ref()
                .map(EditFormState::set_name_mutation)
            else {
                return Task::none();
            };
            update(shell, Message::SubmitMutation(mutation))
        }
        Message::EditStageField(index, field, value) => {
            if let Some(form) = shell
                .edit_form
                .as_mut()
                .and_then(|form| form.stages.get_mut(index))
                .and_then(|stage| stage.parameters.as_mut())
            {
                set_color_field(form, field, value);
            }
            Task::none()
        }
        Message::EditInsertField(field, value) => {
            set_color_field(&mut shell.insert_form, field, value);
            Task::none()
        }
        Message::InsertStage => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Screen::Edit(screen) = &runtime.snapshot.screen else {
                return Task::none();
            };
            match shell
                .insert_form
                .insert(generate_stage_id(&screen.draft), None)
            {
                Ok(mutation) => update(shell, Message::SubmitMutation(mutation)),
                Err(error) => {
                    shell.notice = Some(format!(
                        "Local Float64 error ({:?}): {}",
                        error.field, error.message
                    ));
                    Task::none()
                }
            }
        }
        Message::RemoveStage(index) => {
            let Some(stage) = shell
                .edit_form
                .as_ref()
                .and_then(|form| form.stages.get(index))
            else {
                return Task::none();
            };
            update(
                shell,
                Message::SubmitMutation(EditFormState::remove_stage(stage.stage_id.clone())),
            )
        }
        Message::MoveStageUp(index) => {
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            if index == 0 {
                return Task::none();
            }
            let mutation = EditFormState::move_stage(
                form.stages[index].stage_id.clone(),
                Some(form.stages[index - 1].stage_id.clone()),
            );
            update(shell, Message::SubmitMutation(mutation))
        }
        Message::MoveStageDown(index) => {
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            if index + 1 >= form.stages.len() {
                return Task::none();
            }
            let before = form
                .stages
                .get(index + 2)
                .map(|stage| stage.stage_id.clone());
            let mutation = EditFormState::move_stage(form.stages[index].stage_id.clone(), before);
            update(shell, Message::SubmitMutation(mutation))
        }
        Message::ToggleStage(index) => {
            let Some(stage) = shell
                .edit_form
                .as_ref()
                .and_then(|form| form.stages.get(index))
            else {
                return Task::none();
            };
            update(
                shell,
                Message::SubmitMutation(EditFormState::set_enabled(
                    stage.stage_id.clone(),
                    !stage.enabled,
                )),
            )
        }
        Message::SubmitStageParameters(index) | Message::SubmitStageDefinition(index) => {
            let Some(stage) = shell
                .edit_form
                .as_ref()
                .and_then(|form| form.stages.get(index))
            else {
                return Task::none();
            };
            let Some(parameters) = stage.parameters.as_ref() else {
                shell.notice = Some("Only color_mean_match is editable in v1".into());
                return Task::none();
            };
            let result = if matches!(message, Message::SubmitStageParameters(_)) {
                parameters.replace_parameters(stage.stage_id.clone())
            } else {
                parameters.replace_definition(stage.stage_id.clone())
            };
            match result {
                Ok(mutation) => update(shell, Message::SubmitMutation(mutation)),
                Err(error) => {
                    shell.notice = Some(format!(
                        "Local Float64 error ({:?}): {}",
                        error.field, error.message
                    ));
                    Task::none()
                }
            }
        }
        Message::SetDecisionRule(rule) => {
            if let Some(form) = shell.edit_form.as_mut() {
                form.decision_rule = rule;
                shell.selected_expression_path.clear();
            }
            Task::none()
        }
        Message::SelectExpressionNode(path) => {
            shell.selected_expression_path = path;
            Task::none()
        }
        Message::ReplaceExpressionNode(kind) => {
            let path = shell.selected_expression_path.clone();
            if let Some(root) = expression_tree_mut(shell) {
                root.replace_at(&path, kind);
            }
            Task::none()
        }
        Message::AddExpressionOperand(path) => {
            if let Some(root) = expression_tree_mut(shell) {
                root.add_operand_at(&path);
            }
            Task::none()
        }
        Message::RemoveExpressionOperand { parent, index } => {
            if let Some(root) = expression_tree_mut(shell) {
                root.remove_operand_at(&parent, index);
            }
            shell.selected_expression_path = parent;
            Task::none()
        }
        Message::SetLiteralKind(kind) => {
            if let Some(ExpressionNodeForm::Literal { kind: current, .. }) =
                selected_expression_node_mut(shell)
            {
                *current = kind;
            }
            Task::none()
        }
        Message::EditExpressionValue(value) => {
            if let Some(ExpressionNodeForm::Literal { value: current, .. }) =
                selected_expression_node_mut(shell)
            {
                *current = value;
            }
            Task::none()
        }
        Message::EditExpressionStageId(value) => {
            if let Some(ExpressionNodeForm::StageOutputRef { stage_id, .. }) =
                selected_expression_node_mut(shell)
            {
                *stage_id = value;
            }
            Task::none()
        }
        Message::EditExpressionFieldId(value) => {
            if let Some(ExpressionNodeForm::StageOutputRef { field_id, .. }) =
                selected_expression_node_mut(shell)
            {
                *field_id = value;
            }
            Task::none()
        }
        Message::SetComparisonOperator(value) => {
            if let Some(ExpressionNodeForm::Compare { operator, .. }) =
                selected_expression_node_mut(shell)
            {
                *operator = value;
            }
            Task::none()
        }
        Message::SubmitDecisionRule => {
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            match form.decision_rule_mutation() {
                Ok(mutation) => update(shell, Message::SubmitMutation(mutation)),
                Err(error) => {
                    shell.notice = Some(format!("Local expression error: {error}"));
                    Task::none()
                }
            }
        }
        Message::SubmitMutation(mutation) => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(form) = shell.edit_form.as_ref() else {
                return Task::none();
            };
            if shell.modify_observation.is_some() || shell.command_in_flight {
                return Task::none();
            }
            shell.command_in_flight = true;
            shell.modify_observation = Some(ModifyObservation::start());
            let expected = form.source_version;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.modify_draft(expected, mutation).await },
                Message::Modified,
            )
        }
        Message::Modified(response) => {
            let Some(observation) = shell.modify_observation.as_mut() else {
                return Task::none();
            };
            match observation.observe_response(&response) {
                ModifyOutcome::PendingOrComplete(true) => {
                    finish_modify(shell, Some("Draft modified".into()))
                }
                ModifyOutcome::PendingOrComplete(false) => {
                    shell.notice =
                        Some("Draft response received; waiting for committed snapshot".into());
                }
                ModifyOutcome::Failed(error) => finish_modify(shell, Some(error)),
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
            shell.command_in_flight = false;
            shell.notice = Some(save_response_text(&response));
            refresh_latest_values(shell);
            Task::none()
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
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.enter_production_mode(path).await },
                Message::Entered,
            )
        }
        Message::Entered(response) => {
            shell.command_in_flight = false;
            shell.notice = Some(enter_response_text(&response));
            Task::none()
        }
        Message::StartInspection => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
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
        Message::ReturnHome => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.return_home().await },
                Message::ReturnedHome,
            )
        }
        Message::ReturnedHome(ReturnHomeResponse::ReturnedHome) => {
            shell.command_in_flight = false;
            shell.modify_observation = None;
            shell.edit_form = None;
            shell.selected_expression_path.clear();
            shell.insert_form = ColorMeanMatchForm::default();
            shell.candidate_path = None;
            shell.notice = None;
            shell.presentation = None;
            shell.preview_slot.refresh(None);
            shell.preview = None;
            Task::none()
        }
        Message::ReturnedHome(ReturnHomeResponse::ShuttingDown) => Task::none(),
    }
}

fn refresh_latest_values(shell: &mut Shell) {
    let Some(runtime) = shell.started.as_mut() else {
        return;
    };
    if runtime.snapshots.has_changed().unwrap_or(false) {
        runtime.snapshot = runtime.snapshots.borrow_and_update().clone();
        shell.presentation = match &runtime.snapshot.screen {
            Screen::Edit(screen) => screen.presentation.as_deref().map(presentation_image),
            Screen::Production(screen) => screen.presentation.as_deref().map(presentation_image),
            _ => None,
        };
        if let Screen::Edit(screen) = &runtime.snapshot.screen {
            if let Some(observation) = shell.modify_observation.as_mut() {
                observation.observe_snapshot(screen.draft.draft_version);
                if observation.is_complete() {
                    shell.command_in_flight = false;
                    shell.modify_observation = None;
                    shell.notice = Some("Draft modified".into());
                    shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
                    shell.selected_expression_path.clear();
                }
            } else if shell
                .edit_form
                .as_ref()
                .is_none_or(|form| form.source_version != screen.draft.draft_version)
            {
                shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
                shell.selected_expression_path.clear();
            }
        } else {
            shell.edit_form = None;
            shell.selected_expression_path.clear();
        }
    }
    match shell.preview_slot.refresh(runtime.latest_frame.latest()) {
        PreviewFrameRefresh::Replaced => {
            shell.preview = shell
                .preview_slot
                .frame()
                .map(|frame| preview_frame_image(frame))
        }
        PreviewFrameRefresh::Cleared => shell.preview = None,
        PreviewFrameRefresh::Reused => {}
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

fn finish_modify(shell: &mut Shell, notice: Option<String>) {
    shell.command_in_flight = false;
    shell.modify_observation = None;
    shell.notice = notice;
    if let Some(runtime) = shell.started.as_ref()
        && let Screen::Edit(screen) = &runtime.snapshot.screen
    {
        shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
        shell.selected_expression_path.clear();
    }
}

fn expression_tree_mut(shell: &mut Shell) -> Option<&mut ExpressionNodeForm> {
    let form = shell.edit_form.as_mut()?;
    match &mut form.decision_rule {
        DecisionRuleForm::Expression(node) => Some(node),
        DecisionRuleForm::AlwaysPass | DecisionRuleForm::AlwaysFail => None,
    }
}

fn selected_expression_node_mut(shell: &mut Shell) -> Option<&mut ExpressionNodeForm> {
    let path = shell.selected_expression_path.clone();
    expression_tree_mut(shell)?.node_mut(&path)
}

fn set_color_field(form: &mut ColorMeanMatchForm, field: ColorField, value: String) {
    *match field {
        ColorField::RoiX => &mut form.roi_x,
        ColorField::RoiY => &mut form.roi_y,
        ColorField::RoiWidth => &mut form.roi_width,
        ColorField::RoiHeight => &mut form.roi_height,
        ColorField::TargetHDeg => &mut form.target_h_deg,
        ColorField::TargetS => &mut form.target_s,
        ColorField::TargetV => &mut form.target_v,
        ColorField::ToleranceHDeg => &mut form.tolerance_h_deg,
        ColorField::ToleranceS => &mut form.tolerance_s,
        ColorField::ToleranceV => &mut form.tolerance_v,
    } = value;
}

