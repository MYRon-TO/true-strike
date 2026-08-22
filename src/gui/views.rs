use super::*;

use super::texts::{
    camera_status_text, command_status_text, inspection_status_text, presentation_outcome_text,
};
use iced::widget::{column, row};
pub(super) fn view(shell: &Shell) -> Element<'_, Message> {
    if shell.shutdown == GuiShutdownState::Waiting {
        return container(column![text("True Strike"), text("系统正在关闭…")].spacing(12))
            .padding(24)
            .into();
    }

    let Some(runtime) = shell.started.as_ref() else {
        return container(column![text("True Strike"), text("正在启动…")].spacing(12))
            .padding(24)
            .into();
    };

    let status = column![
        text(format!(
            "摄像头：{}",
            camera_status_text(runtime.snapshot.camera_status)
        )),
        text(format!(
            "检查状态：{}",
            inspection_status_text(&runtime.snapshot.inspection_status)
        )),
        text(format!(
            "操作状态：{}",
            command_status_text(runtime.snapshot.command_status)
        )),
    ]
    .spacing(4);

    let body = match &runtime.snapshot.screen {
        Screen::Unavailable => column![text("正在启动…")],
        Screen::Home => home_view(shell),
        Screen::Edit(screen) => edit_view(shell, screen),
        Screen::Production(screen) => column![
            text("生产模式").size(28),
            text(format!("生产修订号：{}", screen.scheme_revision)),
            text(format!("方案名称：{}", screen.scheme_name)),
            preview_view(shell.preview.as_ref()),
            button("生产检查")
                .on_press_maybe((!shell.command_in_flight).then_some(Message::StartInspection)),
            button("返回主页")
                .on_press_maybe((!shell.command_in_flight).then_some(Message::ReturnHome)),
            presentation_view(screen.presentation.as_deref(), shell.presentation.as_ref()),
        ]
        .spacing(10),
    };

    let mut content = column![status, body, button("退出").on_press(Message::Exit)].spacing(16);
    if let Some(notice) = &shell.notice {
        content = content.push(text(notice));
    }
    container(scrollable(content))
        .padding(24)
        .width(Length::Fill)
        .into()
}

fn home_view(shell: &Shell) -> iced::widget::Column<'_, Message> {
    let candidate = shell
        .candidate_path
        .as_ref()
        .map_or_else(|| "尚未选择方案".into(), |path| path.display().to_string());
    column![
        text("主页").size(28),
        text(format!("当前选择的配置文件：{candidate}")),
        row![
            button("选择方案").on_press_maybe((!shell.dialog_open).then_some(Message::ChooseFile)),
            button("进入编辑模式").on_press_maybe(
                (shell.candidate_path.is_some() && !shell.command_in_flight)
                    .then_some(Message::EnterEdit)
            ),
            button("进入生产模式").on_press_maybe(
                (shell.candidate_path.is_some() && !shell.command_in_flight)
                    .then_some(Message::EnterProduction)
            ),
        ]
        .spacing(8),
    ]
    .spacing(10)
}

fn edit_view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> iced::widget::Column<'a, Message> {
    let locked = shell.command_in_flight || shell.modify_observation.is_some();
    let Some(form) = shell.edit_form.as_ref() else {
        return column![text("编辑模式"), text("正在等待完整草稿信息…")];
    };
    let mut stages = column![text("阶段及参数").size(22)].spacing(8);
    for (index, stage) in form.stages.iter().enumerate() {
        let mut stage_view = column![
            text(format!(
                "{} — color_mean_match — {}",
                stage.stage_id.as_str(),
                if stage.enabled {
                    "已启用"
                } else {
                    "已禁用"
                }
            )),
            row![
                button("上移")
                    .on_press_maybe((!locked && index > 0).then_some(Message::MoveStageUp(index))),
                button("下移").on_press_maybe(
                    (!locked && index + 1 < form.stages.len())
                        .then_some(Message::MoveStageDown(index))
                ),
                button(if stage.enabled { "禁用" } else { "启用" })
                    .on_press_maybe((!locked).then_some(Message::ToggleStage(index))),
                button("移除").on_press_maybe((!locked).then_some(Message::RemoveStage(index))),
            ]
            .spacing(6),
        ]
        .spacing(5);
        if let Some(parameters) = &stage.parameters {
            stage_view = stage_view.push(color_form_view(
                parameters,
                move |field, value| Message::EditStageField(index, field, value),
                locked,
            ));
            stage_view = stage_view.push(
                row![
                    button("更新参数")
                        .on_press_maybe((!locked).then_some(Message::SubmitStageParameters(index))),
                    button("更新阶段定义")
                        .on_press_maybe((!locked).then_some(Message::SubmitStageDefinition(index))),
                ]
                .spacing(6),
            );
        }
        stages = stages.push(container(stage_view).padding(8));
    }

    let name_input = disableable_input("方案名称", &form.name, Message::EditName, locked);
    let decision = decision_rule_view(&form.decision_rule, &shell.selected_expression_path, locked);
    column![
        text("编辑模式").size(28),
        text(format!("配置文件：{}", screen.config_path.display())),
        text(format!(
            "方案标识 scheme_id：{}",
            screen.draft.scheme_id.as_str()
        )),
        text(format!("生产修订号：{}", screen.draft.revision)),
        row![
            name_input,
            button("修改名称").on_press_maybe((!locked).then_some(Message::SubmitName))
        ]
        .spacing(6),
        stages,
        text("新增 color_mean_match 阶段").size(22),
        color_form_view(&shell.insert_form, Message::EditInsertField, locked),
        button("在末尾新增阶段").on_press_maybe((!locked).then_some(Message::InsertStage)),
        decision,
        row![
            button("校验").on_press_maybe((!locked).then_some(Message::ValidateDraft)),
            button("测试检查").on_press_maybe((!locked).then_some(Message::StartTestInspection)),
            button("保存").on_press_maybe((!locked).then_some(Message::SaveDraft)),
            button("返回主页").on_press_maybe((!locked).then_some(Message::ReturnHome)),
        ]
        .spacing(8),
        preview_view(shell.preview.as_ref()),
        presentation_view(screen.presentation.as_deref(), shell.presentation.as_ref()),
    ]
    .spacing(10)
}

fn disableable_input<'a, F>(
    placeholder: &'a str,
    value: &'a str,
    on_input: F,
    disabled: bool,
) -> iced::widget::TextInput<'a, Message>
where
    F: Fn(String) -> Message + 'a,
{
    let input = text_input(placeholder, value);
    if disabled {
        input
    } else {
        input.on_input(on_input)
    }
}

fn color_form_view<'a, F>(
    form: &'a ColorMeanMatchForm,
    message: F,
    disabled: bool,
) -> iced::widget::Column<'a, Message>
where
    F: Fn(ColorField, String) -> Message + Copy + 'a,
{
    let field = |label: &'a str, value: &'a str, kind| {
        let input = text_input(label, value);
        if disabled {
            input
        } else {
            input.on_input(move |value| message(kind, value))
        }
    };
    column![
        row![
            field("ROI 横坐标 roi.x", &form.roi_x, ColorField::RoiX),
            field("ROI 纵坐标 roi.y", &form.roi_y, ColorField::RoiY)
        ]
        .spacing(4),
        row![
            field("ROI 宽度 roi.width", &form.roi_width, ColorField::RoiWidth),
            field(
                "ROI 高度 roi.height",
                &form.roi_height,
                ColorField::RoiHeight
            )
        ]
        .spacing(4),
        row![
            field(
                "目标 HSV 色相 target.h_deg",
                &form.target_h_deg,
                ColorField::TargetHDeg
            ),
            field(
                "目标 HSV 饱和度 target.s",
                &form.target_s,
                ColorField::TargetS
            ),
            field(
                "目标 HSV 明度 target.v",
                &form.target_v,
                ColorField::TargetV
            )
        ]
        .spacing(4),
        row![
            field(
                "HSV 容差色相 tolerance.h_deg",
                &form.tolerance_h_deg,
                ColorField::ToleranceHDeg
            ),
            field(
                "HSV 容差饱和度 tolerance.s",
                &form.tolerance_s,
                ColorField::ToleranceS
            ),
            field(
                "HSV 容差明度 tolerance.v",
                &form.tolerance_v,
                ColorField::ToleranceV
            )
        ]
        .spacing(4),
    ]
    .spacing(4)
}

fn decision_rule_view<'a>(
    rule: &'a DecisionRuleForm,
    selected_path: &'a [usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let mut view = column![
        text("判定规则").size(22),
        row![
            button("始终通过").on_press_maybe(
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysPass)),
            ),
            button("始终不通过").on_press_maybe(
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysFail)),
            ),
            button("表达式").on_press_maybe((!locked).then(|| {
                Message::SetDecisionRule(
                    DecisionRuleForm::Expression(ExpressionNodeForm::default()),
                )
            })),
        ]
        .spacing(4),
    ]
    .spacing(6);

    match rule {
        DecisionRuleForm::AlwaysPass => view = view.push(text("始终通过")),
        DecisionRuleForm::AlwaysFail => view = view.push(text("始终不通过")),
        DecisionRuleForm::Expression(root) => {
            view = view
                .push(text("结构化前缀树"))
                .push(expression_tree_view(
                    root,
                    Vec::new(),
                    selected_path,
                    locked,
                ))
                .push(selected_node_editor(root, selected_path, locked))
                .push(
                    button("修改判定规则")
                        .on_press_maybe((!locked).then_some(Message::SubmitDecisionRule)),
                );
        }
    }
    view
}

fn expression_tree_view<'a>(
    node: &'a ExpressionNodeForm,
    path: Vec<usize>,
    selected_path: &[usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let marker = if path == selected_path { ">" } else { " " };
    let mut view =
        column![
            row![
        text(format!("{}{} {}", "  ".repeat(path.len()), marker, node.summary())),
        button("选择").on_press_maybe(
            (!locked).then(|| Message::SelectExpressionNode(path.clone())),
        ),
    ]
            .spacing(4)
        ]
        .spacing(3);

    match node {
        ExpressionNodeForm::Not(operand) => {
            let mut child = path;
            child.push(0);
            view = view.push(expression_tree_view(operand, child, selected_path, locked));
        }
        ExpressionNodeForm::And(operands) | ExpressionNodeForm::Or(operands) => {
            view = view.push(
                button("添加操作数").on_press_maybe(
                    (!locked && operands.len() < 64)
                        .then(|| Message::AddExpressionOperand(path.clone())),
                ),
            );
            for (index, operand) in operands.iter().enumerate() {
                let mut child = path.clone();
                child.push(index);
                view = view.push(
                    row![
                        expression_tree_view(operand, child, selected_path, locked),
                        button("移除").on_press_maybe((!locked && operands.len() > 2).then(|| {
                            Message::RemoveExpressionOperand {
                                parent: path.clone(),
                                index,
                            }
                        }),),
                    ]
                    .spacing(4),
                );
            }
        }
        ExpressionNodeForm::Compare { left, right, .. } => {
            let mut left_path = path.clone();
            left_path.push(0);
            let mut right_path = path;
            right_path.push(1);
            view = view
                .push(text("左值"))
                .push(expression_tree_view(left, left_path, selected_path, locked))
                .push(text("右值"))
                .push(expression_tree_view(
                    right,
                    right_path,
                    selected_path,
                    locked,
                ));
        }
        ExpressionNodeForm::Literal { .. } | ExpressionNodeForm::StageOutputRef { .. } => {}
    }
    view
}

fn selected_node_editor<'a>(
    root: &'a ExpressionNodeForm,
    selected_path: &[usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let Some(node) = root.node(selected_path) else {
        return column![text("选中的节点已不存在")];
    };
    let kinds = row![
        node_kind_button("字面量 Literal", ExpressionNodeKind::Literal, locked),
        node_kind_button("阶段输出引用", ExpressionNodeKind::StageOutputRef, locked),
        node_kind_button("非 Not", ExpressionNodeKind::Not, locked),
        node_kind_button("与 And", ExpressionNodeKind::And, locked),
        node_kind_button("或 Or", ExpressionNodeKind::Or, locked),
        node_kind_button("比较", ExpressionNodeKind::Compare, locked),
    ]
    .spacing(4);
    let editor: Element<'a, Message> = match node {
        ExpressionNodeForm::Literal { value, .. } => column![
            row![
                button("Bool").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Bool))
                ),
                button("Int64").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Int64))
                ),
                button("Float64").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Float64))
                ),
                button("String").on_press_maybe(
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::String))
                ),
            ]
            .spacing(4),
            disableable_input("字面量值", value, Message::EditExpressionValue, locked),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::StageOutputRef { stage_id, field_id } => row![
            disableable_input(
                "阶段标识 stage_id",
                stage_id,
                Message::EditExpressionStageId,
                locked
            ),
            disableable_input(
                "输出字段标识 field_id",
                field_id,
                Message::EditExpressionFieldId,
                locked
            ),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::Compare { operator, .. } => column![
            text(format!("比较运算符：{operator:?}")),
            row![
                comparison_button("Eq", crate::scheme::ComparisonOperator::Eq, locked),
                comparison_button("Ne", crate::scheme::ComparisonOperator::Ne, locked),
                comparison_button("Lt", crate::scheme::ComparisonOperator::Lt, locked),
                comparison_button("Le", crate::scheme::ComparisonOperator::Le, locked),
                comparison_button("Gt", crate::scheme::ComparisonOperator::Gt, locked),
                comparison_button("Ge", crate::scheme::ComparisonOperator::Ge, locked),
            ]
            .spacing(4),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::Not(_) => text("Not 包含一个可编辑子节点。").into(),
        ExpressionNodeForm::And(operands) | ExpressionNodeForm::Or(operands) => {
            text(format!("{} 个有序操作数", operands.len())).into()
        }
    };
    column![text("选中节点编辑器"), kinds, editor].spacing(5)
}

fn node_kind_button<'a>(
    label: &'a str,
    kind: ExpressionNodeKind,
    locked: bool,
) -> iced::widget::Button<'a, Message> {
    button(label).on_press_maybe((!locked).then_some(Message::ReplaceExpressionNode(kind)))
}

fn comparison_button<'a>(
    label: &'a str,
    operator: crate::scheme::ComparisonOperator,
    locked: bool,
) -> iced::widget::Button<'a, Message> {
    button(label).on_press_maybe((!locked).then_some(Message::SetComparisonOperator(operator)))
}

fn preview_view<'a>(preview: Option<&'a (FrameId, image::Handle)>) -> Element<'a, Message> {
    preview.map_or_else(
        || text("实时预览：无可用帧").into(),
        |(_, handle)| image(handle.clone()).width(Length::Fill).height(360).into(),
    )
}

fn presentation_view<'a>(
    presentation: Option<&'a InspectionPresentation>,
    handle: Option<&'a (FrameId, image::Handle)>,
) -> Element<'a, Message> {
    let Some(presentation) = presentation else {
        return text("最近检查：暂无").into();
    };
    let outcome = presentation_outcome_text(presentation);
    let mut result = column![text(outcome)];
    if let Some((_, handle)) = handle {
        result = result.push(image(handle.clone()).width(320));
    }
    result.into()
}
