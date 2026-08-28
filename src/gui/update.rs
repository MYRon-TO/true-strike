use super::*;

use super::texts::{
    enter_edit_response_text, enter_response_text, extract_color_response_text, form_error_text,
    inspection_response_text, save_response_text, shape_extraction_response_text,
    test_response_text, validate_response_text,
};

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
                | Message::InsertStage
                | Message::RemoveStage(_)
                | Message::MoveStageUp(_)
                | Message::MoveStageDown(_)
                | Message::ToggleStage(_)
                | Message::SubmitStageParameters(_)
                | Message::SubmitStageDefinition(_)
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
                | Message::EditName(_)
                | Message::SubmitName
                | Message::EditStageDisplayName(_)
                | Message::SubmitStageDisplayName
                | Message::EditStageField(..)
                | Message::EditInsertField(..)
                | Message::InsertStage
                | Message::RemoveStage(_)
                | Message::MoveStageUp(_)
                | Message::MoveStageDown(_)
                | Message::ToggleStage(_)
                | Message::SubmitStageParameters(_)
                | Message::SubmitStageDefinition(_)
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
            shell.stage_selection.reconcile(&snapshot.screen);
            shell.started = Some(GuiRuntime {
                client: started.client,
                snapshots: started.snapshots,
                latest_frame: started.latest_frame,
                _editor_catalog: started.editor_catalog,
                snapshot,
                _runtime: started.runtime,
            });
            if shell.shutdown == GuiShutdownState::Waiting {
                shutdown::attach(shell)
            } else {
                Task::none()
            }
        }
        Message::Refresh => refresh::latest_values(shell),
        Message::Exit | Message::WindowClose => leave::request(shell, leave::LeaveIntent::Shutdown),
        Message::ShutdownFinished(_) => {
            shell.shutdown = GuiShutdownState::Completed;
            iced::exit()
        }
        Message::ChooseFile if !shell.dialog_open => {
            shell.dialog_open = true;
            Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .add_filter("JSON 方案文件", &["json"])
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
            shell.edit_error = None;
            shell.notice = Some(enter_edit_response_text(&response));
            let _ = refresh::latest_values(shell);
            Task::none()
        }
        Message::SelectStage(stage_id) => {
            shell.stage_selection.select(stage_id.clone());
            shell.edit_error = None;
            shell.roi_selection.cancel();
            shell.color_extraction = ColorExtractionState::Idle;
            shell.shape_authoring.clear();
            if let Some(Screen::Edit(screen)) = shell
                .started
                .as_ref()
                .map(|runtime| &runtime.snapshot.screen)
                && let Some(stage) = screen.draft.stages.iter().find(|stage| {
                    stage.stage_id == stage_id
                        && stage.operator_id.as_str()
                            == shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID
                })
                && let Ok(form) = ShapeTemplateMatchForm::from_parameters(&stage.parameters)
            {
                shell.shape_form = form;
                shell.shape_display_name = stage.display_name.clone();
            }
            Task::none()
        }
        Message::ExtractColorTarget => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(screen) = color_extraction::edit_screen(&runtime.snapshot.screen) else {
                return Task::none();
            };
            let Some(stage_id) = shell.stage_selection.selected().cloned() else {
                return Task::none();
            };
            let eligible = shell.preview.is_some()
                && !shell.command_in_flight
                && shell.modify_observation.is_none()
                && matches!(shell.roi_selection, RoiSelection::Idle)
                && !shell.shape_authoring.is_active()
                && screen.draft.stages.iter().any(|stage| {
                    stage.stage_id == stage_id
                        && stage.operator_id.as_str() == form::COLOR_MEAN_MATCH_OPERATOR_ID
                });
            if !eligible
                || !shell
                    .color_extraction
                    .begin(stage_id.clone(), screen.draft.draft_version)
            {
                return Task::none();
            }
            shell.command_in_flight = true;
            let version = screen.draft.draft_version;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.extract_color_target(version, stage_id).await },
                Message::ColorTargetExtracted,
            )
        }
        Message::ColorTargetExtracted(response) => {
            shell.command_in_flight = false;
            if !matches!(
                shell.color_extraction,
                ColorExtractionState::Extracting { .. }
            ) {
                shell.color_extraction = ColorExtractionState::Idle;
                shell.notice = Some("提取响应已过期，请重新提取".into());
                return Task::none();
            }
            match response {
                ExtractColorTargetResponse::Candidate(candidate) => {
                    if !shell.color_extraction.receive(candidate) {
                        shell.color_extraction.extraction_failed();
                    }
                }
                error => {
                    shell.notice = Some(extract_color_response_text(&error));
                    shell.color_extraction.extraction_failed();
                }
            }
            Task::none()
        }
        Message::CancelColorTarget => {
            shell.color_extraction.cancel();
            Task::none()
        }
        Message::ConfirmColorTarget => {
            if shell.command_in_flight || shell.modify_observation.is_some() {
                shell.notice = Some("有其他命令正在处理，请稍后再应用候选".into());
                return Task::none();
            }
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Some(screen) = color_extraction::edit_screen(&runtime.snapshot.screen) else {
                shell.color_extraction = ColorExtractionState::Idle;
                return Task::none();
            };
            let mutation = shell
                .color_extraction
                .confirm(screen, shell.stage_selection.selected());
            match mutation {
                Some(mutation) => update(shell, Message::SubmitMutation(mutation)),
                None => {
                    shell.notice = Some("候选已过期，请重新提取".into());
                    Task::none()
                }
            }
        }
        Message::BeginNewShape => {
            let Some(Screen::Edit(screen)) = shell.started.as_ref().map(|r| &r.snapshot.screen)
            else {
                return Task::none();
            };
            if shell.shape_authoring.begin_new_roi(
                screen.mode_session_id,
                screen.draft.draft_version,
                !matches!(shell.color_extraction, ColorExtractionState::Idle),
            ) {
                shell.shape_form = ShapeTemplateMatchForm::default();
                shell.shape_display_name.clear();
                shell.roi_selection.cancel();
                shell.notice = Some("请填写轮廓参数和搜索区域，再明确点击提取".into());
            }
            Task::none()
        }
        Message::EditShapeField(field, value) => {
            set_shape_field(&mut shell.shape_form, field, value);
            Task::none()
        }
        Message::EditShapeDisplayName(value) => {
            shell.shape_display_name = value;
            Task::none()
        }
        Message::ExtractNewShape => extract_shape(shell, None),
        Message::ExtractExistingShape => {
            extract_shape(shell, shell.stage_selection.selected().cloned())
        }
        Message::ShapeExtracted(generation, response) => {
            shell.command_in_flight = false;
            match response {
                ExtractShapeTemplateResponse::Candidate(candidate) => {
                    if !shell.shape_authoring.receive(generation, candidate) {
                        shell.notice = Some("提取响应已过期，请重新提取".into());
                    }
                }
                error => {
                    shell.notice = Some(shape_extraction_response_text(&error));
                    shell.shape_authoring.extraction_failed(generation);
                }
            }
            Task::none()
        }
        Message::CancelShapeAuthoring => {
            shell.shape_authoring.cancel();
            shell.roi_selection.cancel();
            Task::none()
        }
        Message::ConfirmShapeCandidate => confirm_shape(shell),
        Message::SubmitShapeParameters => submit_shape_parameters(shell),
        Message::EditName(value) => {
            if let Some(form) = shell.edit_form.as_mut() {
                form.name = value;
            }
            Task::none()
        }
        Message::EditStageDisplayName(value) => {
            let Some(stage_id) = shell.stage_selection.selected().cloned() else {
                return Task::none();
            };
            if let Some(stage) = shell.edit_form.as_mut().and_then(|form| {
                form.stages
                    .iter_mut()
                    .find(|stage| stage.stage_id == stage_id)
            }) {
                stage.display_name = value;
                shell.edit_error = None;
            }
            Task::none()
        }
        Message::SubmitStageDisplayName => {
            let Some(stage_id) = shell.stage_selection.selected().cloned() else {
                return Task::none();
            };
            let Some(mutation) = shell
                .edit_form
                .as_ref()
                .and_then(|form| form.stage_display_name_mutation(stage_id))
            else {
                return Task::none();
            };
            update(shell, Message::SubmitMutation(mutation))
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
                    shell.notice = Some(format!("参数格式错误：{}", form_error_text(&error)));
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
                shell.notice = Some("当前版本仅支持编辑 color_mean_match 阶段".into());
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
                    shell.notice = Some(format!("参数格式错误：{}", form_error_text(&error)));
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
        Message::SelectExpressionStage(stage_id) => {
            if expression_selection::select_stage(shell, stage_id) {
                shell.notice = None;
            }
            Task::none()
        }
        Message::SelectExpressionField(field_id) => {
            match expression_selection::select_field(shell, field_id) {
                Ok(()) => shell.notice = None,
                Err(error) => shell.notice = Some(format!("表达式引用选择错误：{error}")),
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
                    shell.notice = Some(format!("表达式错误：{error}"));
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
                async move { client.modify_draft(expected, mutation).await },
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
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.enter_production_mode(path).await },
                Message::Entered,
            )
        }
        Message::Entered(response) => {
            shell.command_in_flight = false;
            shell.edit_error = None;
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
            shell.candidate_path = None;
            shell.notice = None;
            shell.presentation = None;
            shell.result_flash.clear();
            shell.preview_slot.refresh(None);
            shell.preview = None;
            Task::none()
        }
        Message::ReturnedHome(ReturnHomeResponse::ShuttingDown) => Task::none(),
        Message::RoiPressed(_)
        | Message::RoiMoved(_)
        | Message::RoiReleased(_)
        | Message::LeaveSave
        | Message::LeaveDiscard
        | Message::LeaveCancel => {
            unreachable!("local interaction messages are handled before command dispatch")
        }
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
    shell.color_extraction.finish_apply();
    shell.edit_error = None;
    shell.roi_selection.cancel();
    if succeeded {
        shell.unsaved_changes = true;
    }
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

fn set_shape_field(form: &mut ShapeTemplateMatchForm, field: ShapeField, value: String) {
    *match field {
        ShapeField::SearchRoiX => &mut form.search_roi_x,
        ShapeField::SearchRoiY => &mut form.search_roi_y,
        ShapeField::SearchRoiWidth => &mut form.search_roi_width,
        ShapeField::SearchRoiHeight => &mut form.search_roi_height,
        ShapeField::LowThreshold => &mut form.preprocessing.low_threshold,
        ShapeField::HighThreshold => &mut form.preprocessing.high_threshold,
        ShapeField::MaximumTranslationX => &mut form.maximum_translation_x_px,
        ShapeField::MaximumTranslationY => &mut form.maximum_translation_y_px,
        ShapeField::MaximumRotation => &mut form.maximum_rotation_deg,
        ShapeField::MaximumMatchDistance => &mut form.maximum_match_distance,
        ShapeField::MinimumCoverage => &mut form.minimum_edge_coverage,
        ShapeField::MaximumMissingRatio => &mut form.maximum_missing_ratio,
        ShapeField::SearchRoi => return,
    } = value;
}

fn extract_shape(shell: &mut Shell, stage_id: Option<StageId>) -> Task<Message> {
    let Ok(values) = shell.shape_form.authoring_values() else {
        shell.notice = Some("轮廓参数格式错误，请检查搜索区域、阈值和匹配范围".into());
        return Task::none();
    };
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    if shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.shape_authoring.is_busy()
        || !matches!(shell.color_extraction, ColorExtractionState::Idle)
        || shell.preview.is_none()
    {
        return Task::none();
    }
    let preprocessing = ShapePreprocessing {
        low_threshold: values.thresholds.low,
        high_threshold: values.thresholds.high,
    };
    let source = match stage_id {
        Some(stage_id) => ShapeExtractionSource::ExistingStage {
            stage_id,
            search_roi: values.search_roi,
            preprocessing,
        },
        None => ShapeExtractionSource::NewStage {
            search_roi: values.search_roi,
            preprocessing,
        },
    };
    let Some(generation) = shell.shape_authoring.begin_extraction(
        screen.mode_session_id,
        screen.draft.draft_version,
        source.clone(),
        false,
    ) else {
        return Task::none();
    };
    shell.command_in_flight = true;
    let client = runtime.client.clone();
    let version = screen.draft.draft_version;
    Task::perform(
        async move {
            (
                generation,
                client.extract_shape_template(version, source).await,
            )
        },
        |(generation, response)| Message::ShapeExtracted(generation, response),
    )
}

fn confirm_shape(shell: &mut Shell) -> Task<Message> {
    if shell.command_in_flight || shell.modify_observation.is_some() {
        return Task::none();
    }
    let Some(candidate) = shell.shape_authoring.candidate().cloned() else {
        return Task::none();
    };
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    let Ok(mutation) = candidate_mutation(
        &screen.draft,
        &candidate,
        &shell.shape_form,
        &shell.shape_display_name,
    ) else {
        shell.notice = Some("候选的搜索区域或阈值已被修改，请重新提取".into());
        return Task::none();
    };
    let began = match &mutation {
        DraftMutation::InsertStage { stage, .. } => shell
            .shape_authoring
            .begin_apply_insert(stage.stage_id.clone()),
        DraftMutation::ReplaceStageParameters { .. } => {
            shell.shape_authoring.begin_apply_replacement()
        }
        _ => unreachable!("shape candidate creates one stage mutation"),
    };
    if !began {
        return Task::none();
    }
    update(shell, Message::SubmitMutation(mutation))
}

fn submit_shape_parameters(shell: &mut Shell) -> Task<Message> {
    if shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.shape_authoring.is_active()
        || !matches!(shell.color_extraction, ColorExtractionState::Idle)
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
    let Some(stage) = screen.draft.stages.iter().find(|stage| {
        stage.stage_id == stage_id
            && stage.operator_id.as_str() == shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID
    }) else {
        return Task::none();
    };
    let Ok(mutation) = ordinary_shape_mutation(stage, &shell.shape_form) else {
        return Task::none();
    };
    update(shell, Message::SubmitMutation(mutation))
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
        Ok(DraftMutation::InsertStage {
            before_stage_id: None,
            stage: crate::scheme::StageConfig {
                stage_id: generate_stage_id(draft),
                display_name: display_name.into(),
                operator_id: crate::domain::id::OperatorId::new(
                    shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID,
                )
                .expect("static operator id"),
                enabled: true,
                parameters,
            },
        })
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
