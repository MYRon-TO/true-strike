use super::*;
use iced::widget::{column, row};

pub(super) fn edit_view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> Element<'a, Message> {
    iced::widget::Responsive::new(move |size| edit_content(shell, screen, size.width)).into()
}

fn edit_content<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    available_width: f32,
) -> Element<'a, Message> {
    let locked = operator_editor::editor_locked(shell);
    let catalog = shell
        .started
        .as_ref()
        .map(|runtime| runtime._editor_catalog.as_ref());
    let Some(form) = shell.edit_form.as_ref() else {
        return container(text("正在等待完整草稿信息…"))
            .center(Length::Fill)
            .into();
    };
    let selected_index = shell.stage_selection.selected().and_then(|selected| {
        form.stages
            .iter()
            .position(|stage| &stage.stage_id == selected)
    });

    let mut stage_list = column![text("阶段列表").size(20)].spacing(6);
    if form.stages.is_empty() {
        stage_list = stage_list.push(text("方案中没有阶段"));
    }
    for (index, stage) in form.stages.iter().enumerate() {
        let selected = selected_index == Some(index);
        stage_list = stage_list.push(
            column![
                button(text(format!(
                    "{}{}. {} · stage_id: {} · {}",
                    if selected { "▶ " } else { "" },
                    index + 1,
                    stage.display_name,
                    stage.stage_id.as_str(),
                    if stage.enabled {
                        "已启用"
                    } else {
                        "已禁用"
                    }
                )))
                .width(Length::Fill)
                .on_press(Message::SelectStage(stage.stage_id.clone())),
                row![
                    button("上移").on_press_maybe(
                        (!locked && index > 0).then_some(Message::MoveStageUp(index))
                    ),
                    button("下移").on_press_maybe(
                        (!locked && index + 1 < form.stages.len())
                            .then_some(Message::MoveStageDown(index))
                    ),
                    button(if stage.enabled { "禁用" } else { "启用" })
                        .on_press_maybe((!locked).then_some(Message::ToggleStage(index))),
                    button("移除").on_press_maybe((!locked).then_some(Message::RemoveStage(index))),
                ]
                .spacing(4)
                .wrap(),
            ]
            .spacing(4),
        );
    }
    stage_list = stage_list.push(text("新增检测阶段").size(18));
    match shell.new_stage_editor {
        None => {
            if let Some(catalog) = catalog {
                let choices = operator_editor::choices(catalog);
                let selected = shell.selected_new_operator.as_ref().and_then(|selected| {
                    choices
                        .iter()
                        .find(|choice| &choice.operator_id == selected)
                        .cloned()
                });
                let supported = shell
                    .selected_new_operator
                    .as_ref()
                    .is_some_and(|id| operator_editor::supports_new_stage(catalog, id));
                stage_list = stage_list
                    .push(
                        iced::widget::pick_list(choices, selected, |choice| {
                            Message::SelectNewOperator(choice.operator_id)
                        })
                        .placeholder("请选择算子"),
                    )
                    .push(button("添加").on_press_maybe(
                        (!locked && supported).then_some(Message::AddSelectedOperator),
                    ));
                if shell.selected_new_operator.is_some() && !supported {
                    stage_list = stage_list.push(text("当前版本不支持该算子的新增表单"));
                }
            }
        }
        Some(operator_editor::OperatorEditorKind::ColorMeanMatch) => {
            stage_list = stage_list
                .push(text("ROI 颜色均值匹配"))
                .push(disableable_input(
                    "阶段显示名称",
                    &shell.insert_display_name,
                    Message::EditInsertDisplayName,
                    locked,
                ))
                .push(color_form_view(
                    &shell.insert_form,
                    Message::EditInsertField,
                    Message::SetInsertToleranceMode,
                    Message::SetInsertTolerancePercent,
                    Message::EditInsertTolerancePercent,
                    locked,
                ))
                .push(color_extraction_view::new_stage_view(shell, screen))
                .push(
                    row![
                        button("新增颜色阶段")
                            .on_press_maybe((!locked).then_some(Message::InsertStage)),
                        button("取消新增").on_press_maybe(
                            (!shell.command_in_flight).then_some(Message::CancelNewStage)
                        ),
                    ]
                    .spacing(6)
                    .wrap(),
                );
        }
        Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch) => {
            stage_list = stage_list.push(shape_authoring_view::new_stage_view(shell, screen));
        }
    }

    let parameters: Element<'a, Message> = selected_index.map_or_else(
        || container(text("未选择阶段")).center_x(Length::Fill).into(),
        |index| {
            let stage = &form.stages[index];
            let is_shape = shape_authoring_view::placement_for_selected(shell, screen).is_some();
            let name_error = shell
                .edit_error
                .as_ref()
                .and_then(|error| match &error.target {
                    ErrorTarget::Stage {
                        index: error_index,
                        area: StageErrorArea::DisplayName,
                    } if *error_index == index as u64 => Some(error.message.as_str()),
                    _ => None,
                });
            let mut panel = column![
                text("当前阶段参数").size(20),
                text(format!("stage_id：{}", stage.stage_id.as_str())),
                text(format!("名称：{}", stage.display_name)),
                text(format!(
                    "状态：{}",
                    if stage.enabled {
                        "已启用"
                    } else {
                        "已禁用"
                    }
                )),
            ]
            .spacing(6);
            panel = panel.push(
                row![
                    disableable_input(
                        "阶段显示名称",
                        &stage.display_name,
                        Message::EditStageDisplayName,
                        locked,
                    ),
                    button("提交阶段名称")
                        .on_press_maybe((!locked).then_some(Message::SubmitStageDisplayName),),
                ]
                .spacing(6)
                .wrap(),
            );
            if let Some(error) = name_error {
                panel = panel.push(text(error));
            }
            if let Some(shape_authoring) = shape_authoring_view::existing_stage_view(shell, screen)
            {
                panel = panel.push(shape_authoring);
            }
            if let Some(parameters) = &stage.parameters {
                panel = panel
                    .push(color_form_view(
                        parameters,
                        move |field, value| Message::EditStageField(index, field, value),
                        move |mode| Message::SetStageToleranceMode(index, mode),
                        move |value| Message::SetStageTolerancePercent(index, value),
                        move |text| Message::EditStageTolerancePercent(index, text),
                        locked,
                    ))
                    .push(button("更新参数").on_press_maybe(
                        (!locked).then_some(Message::SubmitStageParameters(index)),
                    ));
                panel = panel.push(color_extraction_view::view(shell, screen, index));
            } else if !is_shape {
                panel = panel.push(text("当前阶段类型不支持参数编辑"));
            }
            panel.into()
        },
    );

    let scheme_editor = column![
        text("方案与判定规则").size(20),
        row![
            disableable_input("方案名称", &form.name, Message::EditName, locked),
            button("修改名称").on_press_maybe((!locked).then_some(Message::SubmitName)),
        ]
        .spacing(6)
        .wrap(),
        decision_rule_view(
            &form.decision_rule,
            &shell.selected_expression_path,
            &screen.draft,
            catalog,
            locked,
        ),
    ]
    .spacing(8);

    column![
        row![
            column![
                text("编辑模式").size(28),
                text(format!("配置文件：{}", screen.config_path.display())),
                text(format!(
                    "方案：{} · 修订号 {} · {}",
                    screen.draft.name,
                    screen.draft.revision,
                    if shell.unsaved_changes {
                        "有未保存修改"
                    } else {
                        "已保存"
                    }
                )),
            ]
            .spacing(3),
            row![
                button("校验").on_press_maybe((!locked).then_some(Message::ValidateDraft)),
                button("测试检查")
                    .on_press_maybe((!locked).then_some(Message::StartTestInspection)),
                button("保存").on_press_maybe((!locked).then_some(Message::SaveDraft)),
                button("返回主页").on_press_maybe((!locked).then_some(Message::ReturnHome)),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(20)
        .wrap(),
        {
            let wide = available_width >= 1_300.0;
            let panels = row![
                container(
                    scrollable(stage_list)
                        .width(Length::Fill)
                        .height(Length::Fill)
                )
                .padding(8)
                .width(340)
                .height(Length::Fill),
                container(
                    column![
                        text("实时预览").size(20),
                        roi::preview(
                            shell.preview.clone(),
                            roi::preview_authoritative_roi(
                                screen,
                                shell.stage_selection.selected(),
                                shell.new_stage_editor,
                            ),
                            shell.roi_selection.temporary_rect(),
                            !locked && shell.leave_state.is_none(),
                            shell.roi_selection.is_dragging(),
                            shell.result_flash.tone(),
                        ),
                        text("最近一次测试结果").size(20),
                        scrollable(result_views::presentation_view(
                            screen.presentation.as_deref(),
                            shell.presentation.as_ref()
                        ))
                        .width(Length::Fill)
                        .height(160),
                    ]
                    .spacing(8),
                )
                .padding(8)
                .width(if wide {
                    Length::Fill
                } else {
                    Length::Fixed(480.0)
                })
                .height(Length::Fill),
                container(
                    scrollable(column![parameters, scheme_editor].spacing(16))
                        .width(Length::Fill)
                        .height(Length::Fill),
                )
                .padding(8)
                .width(480)
                .height(Length::Fill),
            ]
            .spacing(10)
            .height(Length::Fill);

            let panels: Element<'a, Message> = if wide {
                panels.into()
            } else {
                scrollable(panels)
                    .direction(iced::widget::scrollable::Direction::Horizontal(
                        iced::widget::scrollable::Scrollbar::new(),
                    ))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            };
            panels
        },
    ]
    .spacing(10)
    .height(Length::Fill)
    .into()
}

fn disableable_input<'a, F>(
    label: &'a str,
    value: &'a str,
    on_input: F,
    disabled: bool,
) -> Element<'a, Message>
where
    F: Fn(String) -> Message + 'a,
{
    operator_editor::labeled_input(label, value, on_input, disabled)
}

fn color_form_view<'a, F, M, P, I>(
    form: &'a ColorMeanMatchForm,
    message: F,
    mode_message: M,
    percent_message: P,
    input_message: I,
    disabled: bool,
) -> iced::widget::Column<'a, Message>
where
    F: Fn(ColorField, String) -> Message + Copy + 'a,
    M: Fn(crate::gui::tolerance::ToleranceEditMode) -> Message + Copy + 'a,
    P: Fn(u8) -> Message + Copy + 'a,
    I: Fn(String) -> Message + Copy + 'a,
{
    use crate::gui::tolerance::{ToleranceEditMode, TolerancePercentState};
    let field = |label: &'a str, value: &'a str, kind| {
        operator_editor::labeled_input(label, value, move |value| message(kind, value), disabled)
    };
    let slider_percent = match form.tolerance_percent_state {
        TolerancePercentState::Mapped(percent) => percent,
        TolerancePercentState::Custom => crate::gui::tolerance::DEFAULT_TOLERANCE_PERCENT,
    };
    column![
        row![
            field("ROI 横坐标 roi.x", &form.roi_x, ColorField::RoiX),
            field("ROI 纵坐标 roi.y", &form.roi_y, ColorField::RoiY)
        ]
        .spacing(4)
        .wrap(),
        row![
            field("ROI 宽度 roi.width", &form.roi_width, ColorField::RoiWidth),
            field(
                "ROI 高度 roi.height",
                &form.roi_height,
                ColorField::RoiHeight
            )
        ]
        .spacing(4)
        .wrap(),
        row![
            field(
                "目标色相 target.h_deg",
                &form.target_h_deg,
                ColorField::TargetHDeg
            ),
            field("目标饱和度 target.s", &form.target_s, ColorField::TargetS),
            field("目标明度 target.v", &form.target_v, ColorField::TargetV)
        ]
        .spacing(4)
        .wrap(),
        row![
            button("简化")
                .on_press_maybe((!disabled).then_some(mode_message(ToleranceEditMode::Simplified))),
            button("详细")
                .on_press_maybe((!disabled).then_some(mode_message(ToleranceEditMode::Detailed))),
            text(match form.tolerance_percent_state {
                TolerancePercentState::Mapped(percent) => format!("当前容错度：{percent}%"),
                TolerancePercentState::Custom => "当前容错度：自定义".into(),
            })
        ]
        .spacing(4)
        .wrap(),
        match form.tolerance_edit_mode {
            ToleranceEditMode::Simplified => {
                let slider: Element<'a, Message> =
                    iced::widget::slider(0..=100, slider_percent, percent_message).into();
                column![
                    slider,
                    iced::widget::text_input("整数 0..100", &form.tolerance_percent_input.text)
                        .on_input_maybe((!disabled).then_some(input_message)),
                    text(form.tolerance_percent_input.error.unwrap_or("")),
                ]
                .spacing(4)
            }
            ToleranceEditMode::Detailed => column![
                row![
                    field(
                        "容差色相 tolerance.h_deg",
                        &form.tolerance_h_deg,
                        ColorField::ToleranceHDeg
                    ),
                    field(
                        "容差饱和度 tolerance.s",
                        &form.tolerance_s,
                        ColorField::ToleranceS
                    ),
                    field(
                        "容差明度 tolerance.v",
                        &form.tolerance_v,
                        ColorField::ToleranceV
                    )
                ]
                .spacing(4)
                .wrap()
            ]
            .spacing(4),
        },
    ]
    .spacing(4)
}

fn decision_rule_view<'a>(
    rule: &'a DecisionRuleForm,
    selected_path: &'a [usize],
    snapshot: &'a crate::app_controller::snapshot::DraftConfigSnapshot,
    catalog: Option<&'a crate::scheme::OperatorEditorCatalog>,
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let mut view = column![
        text("判定规则").size(18),
        row![
            button("始终通过").on_press_maybe(
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysPass))
            ),
            button("始终不通过").on_press_maybe(
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysFail))
            ),
            button("表达式").on_press_maybe((!locked).then(|| Message::SetDecisionRule(
                DecisionRuleForm::Expression(ExpressionNodeForm::default())
            ))),
        ]
        .spacing(4)
        .wrap(),
    ]
    .spacing(6);
    match rule {
        DecisionRuleForm::AlwaysPass => view.push(text("始终通过")),
        DecisionRuleForm::AlwaysFail => view.push(text("始终不通过")),
        DecisionRuleForm::Expression(root) => {
            view = view
                .push(expression_tree_view(root, vec![], selected_path, locked))
                .push(selected_node_editor(
                    root,
                    selected_path,
                    snapshot,
                    catalog,
                    locked,
                ))
                .push(
                    button("修改判定规则")
                        .on_press_maybe((!locked).then_some(Message::SubmitDecisionRule)),
                );
            view
        }
    }
}

fn expression_tree_view<'a>(
    node: &'a ExpressionNodeForm,
    path: Vec<usize>,
    selected_path: &[usize],
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let mut view = column![
        row![
            text(format!(
                "{}{} {}",
                "  ".repeat(path.len()),
                if path == selected_path { "▶" } else { "" },
                node.summary()
            )),
            button("选择")
                .on_press_maybe((!locked).then(|| Message::SelectExpressionNode(path.clone())))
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
                        }))
                    ]
                    .spacing(4)
                    .wrap(),
                );
            }
        }
        ExpressionNodeForm::Compare { left, right, .. } => {
            let mut left_path = path.clone();
            left_path.push(0);
            let mut right_path = path;
            right_path.push(1);
            view = view
                .push(expression_tree_view(left, left_path, selected_path, locked))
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
    selected_path: &'a [usize],
    snapshot: &'a crate::app_controller::snapshot::DraftConfigSnapshot,
    catalog: Option<&'a crate::scheme::OperatorEditorCatalog>,
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let Some(node) = root.node(selected_path) else {
        return column![text("选中的节点已不存在")];
    };
    let kinds = row![
        kind_button("字面量", ExpressionNodeKind::Literal, locked),
        kind_button("阶段输出", ExpressionNodeKind::StageOutputRef, locked),
        kind_button("非", ExpressionNodeKind::Not, locked),
        kind_button("与", ExpressionNodeKind::And, locked),
        kind_button("或", ExpressionNodeKind::Or, locked),
        kind_button("比较", ExpressionNodeKind::Compare, locked),
    ]
    .spacing(3);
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
            .spacing(3),
            disableable_input("字面量值", value, Message::EditExpressionValue, locked),
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::StageOutputRef { reference } => catalog.map_or_else(
            || text("正在等待表达式引用目录…").into(),
            |catalog| {
                expression_reference_view::stage_output_ref_view(
                    reference,
                    root,
                    selected_path,
                    snapshot,
                    catalog,
                    locked,
                )
            },
        ),
        ExpressionNodeForm::Compare { operator, .. } => column![
            text(format!("比较运算符：{operator:?}")),
            row![
                compare_button("Eq", crate::scheme::ComparisonOperator::Eq, locked),
                compare_button("Ne", crate::scheme::ComparisonOperator::Ne, locked),
                compare_button("Lt", crate::scheme::ComparisonOperator::Lt, locked),
                compare_button("Le", crate::scheme::ComparisonOperator::Le, locked),
                compare_button("Gt", crate::scheme::ComparisonOperator::Gt, locked),
                compare_button("Ge", crate::scheme::ComparisonOperator::Ge, locked),
            ]
            .spacing(3)
        ]
        .spacing(4)
        .into(),
        ExpressionNodeForm::Not(_) => text("Not 包含一个子节点").into(),
        ExpressionNodeForm::And(values) | ExpressionNodeForm::Or(values) => {
            text(format!("{} 个操作数", values.len())).into()
        }
    };
    column![text("选中节点编辑器"), kinds, editor].spacing(5)
}

fn kind_button(
    label: &str,
    kind: ExpressionNodeKind,
    locked: bool,
) -> iced::widget::Button<'_, Message> {
    button(label).on_press_maybe((!locked).then_some(Message::ReplaceExpressionNode(kind)))
}
fn compare_button(
    label: &str,
    operator: crate::scheme::ComparisonOperator,
    locked: bool,
) -> iced::widget::Button<'_, Message> {
    button(label).on_press_maybe((!locked).then_some(Message::SetComparisonOperator(operator)))
}
