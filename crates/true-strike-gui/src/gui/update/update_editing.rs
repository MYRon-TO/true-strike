use super::*;

pub(super) fn update_editing(shell: &mut Shell, message: Message) -> Task<Message> {
    match message {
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
                if matches!(
                    shell.edit_error.as_ref().map(|e| &e.target),
                    Some(ErrorTarget::Stage {
                        area: StageErrorArea::DisplayName,
                        ..
                    })
                ) {
                    shell.edit_error = None;
                }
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
        Message::EditInsertDisplayName(value) => {
            shell.insert_display_name = value;
            Task::none()
        }
        Message::EditInsertField(field, value) => {
            set_color_field(&mut shell.insert_form, field, value);
            Task::none()
        }
        Message::SetStageToleranceMode(index, mode) => {
            if let Some(form) = shell
                .edit_form
                .as_mut()
                .and_then(|form| form.stages.get_mut(index))
                .and_then(|stage| stage.parameters.as_mut())
            {
                form.set_tolerance_edit_mode(mode);
            }
            Task::none()
        }
        Message::SetStageTolerancePercent(index, percent) => {
            if let Some(form) = shell
                .edit_form
                .as_mut()
                .and_then(|form| form.stages.get_mut(index))
                .and_then(|stage| stage.parameters.as_mut())
            {
                form.set_tolerance_percent(percent);
            }
            Task::none()
        }
        Message::EditStageTolerancePercent(index, text) => {
            if let Some(form) = shell
                .edit_form
                .as_mut()
                .and_then(|form| form.stages.get_mut(index))
                .and_then(|stage| stage.parameters.as_mut())
            {
                form.edit_tolerance_percent(text);
            }
            Task::none()
        }
        Message::SetInsertToleranceMode(mode) => {
            shell.insert_form.set_tolerance_edit_mode(mode);
            Task::none()
        }
        Message::SetInsertTolerancePercent(percent) => {
            shell.insert_form.set_tolerance_percent(percent);
            Task::none()
        }
        Message::EditInsertTolerancePercent(text) => {
            shell.insert_form.edit_tolerance_percent(text);
            Task::none()
        }
        Message::InsertStage => {
            if shell.new_stage_editor != Some(operator_editor::OperatorEditorKind::ColorMeanMatch) {
                return Task::none();
            }
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            let Screen::Edit(screen) = &runtime.snapshot.screen else {
                return Task::none();
            };
            let parameters = match shell.insert_form.edit_values() {
                Ok(parameters) => parameters,
                Err(error) => {
                    shell.notice = Some(format!("参数格式错误：{}", form_error_text(&error)));
                    return Task::none();
                }
            };
            let Some(operator_id) = shell.selected_new_operator.clone() else {
                return Task::none();
            };
            let Some(channel) = shell.edit_channel.clone() else {
                return Task::none();
            };
            match operator_editor::insert_color_request(
                channel,
                &screen.draft,
                operator_id,
                shell.insert_display_name.clone(),
                parameters,
            ) {
                Ok(mutation) => {
                    if let EditRequest::InsertColor { stage_id, .. } = &mutation {
                        shell.pending_insert_stage_id = Some(stage_id.clone());
                    }
                    update(shell, Message::SubmitMutation(mutation))
                }
                Err(error) => {
                    shell.notice = Some(error.into());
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
            if index == 0 || index >= form.stages.len() {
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
            if index >= form.stages.len().saturating_sub(1) {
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
        Message::SubmitStageParameters(index) => {
            let Some(stage) = shell
                .edit_form
                .as_ref()
                .and_then(|form| form.stages.get(index))
            else {
                return Task::none();
            };
            let Some(parameters) = stage.parameters.as_ref() else {
                shell.notice = Some(format!(
                    "当前版本仅支持编辑 {} 阶段",
                    stage_operator_name(shell, &stage.stage_id)
                ));
                return Task::none();
            };
            match parameters.edit_request(stage.stage_id.clone()) {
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
            if expression_tree_mut(shell).is_some_and(|root| root.replace_at(&path, kind))
                && kind == ExpressionNodeKind::StageOutputRef
            {
                // Empty candidate categories are shown inline by the reference editor.
                let _ = expression_selection::select(
                    shell,
                    expression_selection::Selection::NewReference,
                );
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
        Message::SelectExpressionChannel(channel) => {
            select_reference(shell, expression_selection::Selection::Channel(channel))
        }
        Message::SelectExpressionStage(stage) => {
            select_reference(shell, expression_selection::Selection::Stage(stage))
        }
        Message::SelectExpressionField(stage, field) => {
            select_reference(shell, expression_selection::Selection::Field(stage, field))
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
        _ => unreachable!("message dispatched to the wrong update category"),
    }
}

fn select_reference(
    shell: &mut Shell,
    selection: expression_selection::Selection,
) -> Task<Message> {
    shell.notice = expression_selection::select(shell, selection)
        .err()
        .map(|error| format!("表达式引用选择错误：{error}"));
    Task::none()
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
    if matches!(
        field,
        ColorField::ToleranceHDeg | ColorField::ToleranceS | ColorField::ToleranceV
    ) {
        form.refresh_tolerance_percent_state();
    }
}
