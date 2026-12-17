use super::*;
use iced::widget::{button, column, row, scrollable};

/// Space between the selected node subtree and its outline.
const SELECTION_OUTLINE_PADDING: f32 = 4.0;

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
        return container(style::plain_panel(style::muted("正在等待完整草稿信息…")).max_width(420))
            .center(Length::Fill)
            .into();
    };
    let selected_index = shell.stage_selection.selected().and_then(|selected| {
        form.stages
            .iter()
            .position(|stage| &stage.stage_id == selected)
    });

    let stage_panel = stage_panel(shell, form, selected_index, catalog, locked, screen);
    let preview_panel = preview_panel(shell, screen, locked);
    let details = scrollable(
        column![
            parameters_panel(shell, form, selected_index, locked, screen),
            scheme_panel(shell, form, catalog, locked, screen),
        ]
        .spacing(10)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill);

    column![edit_header(shell, screen, locked), {
        let wide = available_width >= 1_300.0;
        let panels = row![
            stage_panel.width(340).height(Length::Fill),
            container(preview_panel)
                .width(if wide {
                    Length::Fill
                } else {
                    Length::Fixed(480.0)
                })
                .height(Length::Fill),
            container(details).width(480).height(Length::Fill),
        ]
        .spacing(10)
        .width(Length::Fill)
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
    },]
    .spacing(10)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Page heading, scheme identity, save state, and the screen-level actions.
fn edit_header<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    locked: bool,
) -> Element<'a, Message> {
    let save_state: Element<'static, Message> = if shell.unsaved_changes {
        style::warning("保存状态：有未保存修改").into()
    } else {
        style::success("保存状态：已保存").into()
    };
    style::plain_panel(
        row![
            column![
                style::page_title("编辑模式"),
                style::muted(format!("配置文件：{}", screen.config_path.display())),
                style::muted(format!(
                    "方案：{} · 修订号 {}",
                    screen.draft.name, screen.draft.revision
                )),
                save_state,
                style::error(shell.edit_error.as_ref().map_or("", |e| e.message.as_str())),
            ]
            .spacing(3)
            .width(Length::Fill),
            row![
                style::action("校验", (!locked).then_some(Message::ValidateDraft)),
                style::action(
                    "测试本通道",
                    shell
                        .edit_channel
                        .clone()
                        .filter(|_| !locked)
                        .map(|id| Message::StartTestInspection(InspectionScope::Channel(id)))
                ),
                style::action(
                    "测试完整工件",
                    (!locked).then_some(Message::StartTestInspection(InspectionScope::Workpiece))
                ),
                style::primary_action("保存", (!locked).then_some(Message::SaveDraft)),
                style::action("返回主页", (!locked).then_some(Message::ReturnHome)),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(20)
        .wrap(),
    )
    .into()
}

/// Stage list, stage ordering actions, and the entry point for a new stage.
fn stage_panel<'a>(
    shell: &'a Shell,
    form: &'a EditFormState,
    selected_index: Option<usize>,
    catalog: Option<&'a crate::scheme::OperatorEditorCatalog>,
    locked: bool,
    screen: &'a EditScreenSnapshot,
) -> iced::widget::Container<'a, Message> {
    let mut stage_list = column![].spacing(6).width(Length::Fill);
    if form.stages.is_empty() {
        stage_list = stage_list.push(style::muted("当前通道没有阶段"));
    }
    for (index, stage) in form.stages.iter().enumerate() {
        let selected = selected_index == Some(index);
        let name = format!(
            "{}{}. {}",
            if selected { "▶ " } else { "" },
            index + 1,
            stage.display_name
        );
        let meta = format!(
            "stage_id：{} · {}",
            stage.stage_id.as_str(),
            if stage.enabled {
                "已启用"
            } else {
                "已禁用"
            }
        );
        stage_list = stage_list.push(style::inset(
            column![
                button(
                    column![text(name), style::caption(meta)]
                        .spacing(2)
                        .width(Length::Fill)
                )
                .width(Length::Fill)
                .padding([6, 8])
                .style(style::row_style(selected))
                .on_press(Message::SelectStage(stage.stage_id.clone())),
                row![
                    style::compact_action(
                        "上移",
                        (!locked && index > 0).then_some(Message::MoveStageUp(index))
                    ),
                    style::compact_action(
                        "下移",
                        (!locked && index + 1 < form.stages.len())
                            .then_some(Message::MoveStageDown(index))
                    ),
                    style::compact_action(
                        if stage.enabled { "禁用" } else { "启用" },
                        (!locked).then_some(Message::ToggleStage(index))
                    ),
                    style::danger_action("移除", (!locked).then_some(Message::RemoveStage(index))),
                ]
                .spacing(4)
                .wrap(),
            ]
            .spacing(6)
            .width(Length::Fill),
        ));
    }

    style::panel(
        "通道与阶段管理",
        scrollable(
            column![
                channels::view(shell, screen, locked),
                style::section_title(shell.edit_channel.as_ref().map_or_else(
                    || "请选择或添加通道".into(),
                    |id| format!("当前通道：{}", id.as_str())
                )),
                stage_list,
                style::inset(
                    column![
                        style::section_title("新增检测阶段"),
                        new_stage_controls(shell, catalog, locked, screen),
                    ]
                    .spacing(8)
                    .width(Length::Fill),
                ),
            ]
            .spacing(12)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill),
    )
}

fn new_stage_controls<'a>(
    shell: &'a Shell,
    catalog: Option<&'a crate::scheme::OperatorEditorCatalog>,
    locked: bool,
    screen: &'a EditScreenSnapshot,
) -> Element<'a, Message> {
    if shell.edit_channel.is_none() {
        return style::muted("先选择通道").into();
    }
    match shell.new_stage_editor {
        None => {
            let Some(catalog) = catalog else {
                return column![].into();
            };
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
            let mut controls = column![
                row![
                    iced::widget::pick_list(choices, selected, |choice| {
                        Message::SelectNewOperator(choice.operator_id)
                    })
                    .placeholder("请选择算子")
                    .width(Length::Fill),
                    style::primary_action(
                        "添加",
                        (!locked && supported).then_some(Message::AddSelectedOperator)
                    ),
                ]
                .spacing(6)
                .width(Length::Fill)
                .align_y(iced::Alignment::Center)
                .wrap(),
            ]
            .spacing(6)
            .width(Length::Fill);
            if shell.selected_new_operator.is_some() && !supported {
                controls = controls.push(style::muted("当前版本不支持该算子的新增表单"));
            }
            controls.into()
        }
        Some(operator_editor::OperatorEditorKind::ColorMeanMatch) => column![
            style::muted("算子：ROI 颜色均值匹配"),
            disableable_input(
                "阶段显示名称",
                &shell.insert_display_name,
                Message::EditInsertDisplayName,
                locked,
            ),
            color_form_view(
                &shell.insert_form,
                Message::EditInsertField,
                Message::SetInsertToleranceMode,
                Message::SetInsertTolerancePercent,
                Message::EditInsertTolerancePercent,
                locked,
            ),
            color_extraction_view::new_stage_view(shell, screen),
            row![
                style::primary_action("新增颜色阶段", (!locked).then_some(Message::InsertStage)),
                style::action(
                    "取消新增",
                    (!shell.command_in_flight).then_some(Message::CancelNewStage)
                ),
            ]
            .spacing(6)
            .wrap(),
        ]
        .spacing(8)
        .width(Length::Fill)
        .into(),
        Some(operator_editor::OperatorEditorKind::ShapeTemplateMatch) => {
            shape_authoring_view::new_stage_view(shell, screen)
        }
    }
}

/// Live preview and the short result summary of the last test inspection.
fn preview_panel<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    locked: bool,
) -> Element<'a, Message> {
    column![
        style::panel(
            shell.edit_channel.as_ref().map_or_else(
                || "实时预览 · 未选择通道".into(),
                |id| format!("实时预览 · {}", id.as_str())
            ),
            container(roi::preview(
                shell.edit_preview().and_then(|p| p.image.clone()),
                roi::preview_authoritative_roi(
                    screen,
                    shell.edit_channel.as_ref(),
                    shell.stage_selection.selected(),
                    shell.new_stage_editor,
                ),
                shell.roi_selection.temporary_rect(),
                !locked && shell.leave_state.is_none(),
                shell.roi_selection.is_dragging(),
            ))
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .height(Length::Fill),
        style::panel(
            "最近一次测试结果",
            scrollable(result_views::presentation_view(
                screen.presentation.as_deref(),
                shell
            ))
            .width(Length::Fill)
            .height(180),
        ),
    ]
    .spacing(10)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Parameters of the selected stage, including its operator-specific editor.
fn parameters_panel<'a>(
    shell: &'a Shell,
    form: &'a EditFormState,
    selected_index: Option<usize>,
    locked: bool,
    screen: &'a EditScreenSnapshot,
) -> iced::widget::Container<'a, Message> {
    if shell.new_stage_editor.is_some() {
        return style::panel(
            "当前阶段参数",
            style::muted("正在新增阶段，请在左侧填写参数或取消新增"),
        );
    }
    let Some(index) = selected_index else {
        return style::panel("当前阶段参数", style::muted("未选择阶段"));
    };
    let stage = &form.stages[index];
    let is_shape = shape_authoring_view::placement_for_selected(shell, screen).is_some();
    let name_error = shell
        .edit_error
        .as_ref()
        .and_then(|error| match &error.target {
            ErrorTarget::Stage {
                channel_index,
                index: error_index,
                area: StageErrorArea::DisplayName,
            } if screen
                .draft
                .channels
                .get(*channel_index as usize)
                .is_some_and(|c| Some(&c.channel_id) == shell.edit_channel.as_ref())
                && *error_index == index as u64 =>
            {
                Some(error.message.as_str())
            }
            _ => None,
        });
    let mut content = column![
        row![
            style::muted(format!("stage_id：{}", stage.stage_id.as_str())),
            style::muted(format!(
                "状态：{}",
                if stage.enabled {
                    "已启用"
                } else {
                    "已禁用"
                }
            )),
        ]
        .spacing(14)
        .wrap(),
        style::body(format!("名称：{}", stage.display_name)),
        row![
            disableable_input(
                "阶段显示名称",
                &stage.display_name,
                Message::EditStageDisplayName,
                locked,
            ),
            style::action(
                "提交阶段名称",
                (!locked).then_some(Message::SubmitStageDisplayName)
            ),
        ]
        .spacing(6)
        .width(Length::Fill)
        .align_y(iced::Alignment::Center)
        .wrap(),
    ]
    .spacing(8)
    .width(Length::Fill);
    if let Some(error) = name_error {
        content = content.push(style::error(error));
    }
    if let Some(shape_authoring) = shape_authoring_view::existing_stage_view(shell, screen) {
        content = content.push(shape_authoring);
    }
    if let Some(parameters) = &stage.parameters {
        content = content
            .push(color_form_view(
                parameters,
                move |field, value| Message::EditStageField(index, field, value),
                move |mode| Message::SetStageToleranceMode(index, mode),
                move |value| Message::SetStageTolerancePercent(index, value),
                move |text| Message::EditStageTolerancePercent(index, text),
                locked,
            ))
            .push(row![style::primary_action(
                "更新参数",
                (!locked).then_some(Message::SubmitStageParameters(index))
            )])
            .push(color_extraction_view::view(shell, screen, index));
    } else if !is_shape {
        content = content.push(style::muted("当前阶段类型不支持参数编辑"));
    }
    style::panel("当前阶段参数", content)
}

/// Scheme name and decision rule editor.
fn scheme_panel<'a>(
    shell: &'a Shell,
    form: &'a EditFormState,
    catalog: Option<&'a crate::scheme::OperatorEditorCatalog>,
    locked: bool,
    screen: &'a EditScreenSnapshot,
) -> iced::widget::Container<'a, Message> {
    style::panel(
        "方案与整件判定规则",
        column![
            row![
                disableable_input("方案名称", &form.name, Message::EditName, locked),
                style::action("修改名称", (!locked).then_some(Message::SubmitName)),
            ]
            .spacing(6)
            .width(Length::Fill)
            .align_y(iced::Alignment::Center)
            .wrap(),
            decision_rule_view(
                &form.decision_rule,
                &shell.selected_expression_path,
                &screen.draft,
                catalog,
                locked,
            ),
        ]
        .spacing(20)
        .width(Length::Fill),
    )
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
        style::muted("ROI 与目标颜色"),
        row![
            field("ROI 横坐标 roi.x", &form.roi_x, ColorField::RoiX),
            field("ROI 纵坐标 roi.y", &form.roi_y, ColorField::RoiY)
        ]
        .spacing(8)
        .width(Length::Fill)
        .wrap(),
        row![
            field("ROI 宽度 roi.width", &form.roi_width, ColorField::RoiWidth),
            field(
                "ROI 高度 roi.height",
                &form.roi_height,
                ColorField::RoiHeight
            )
        ]
        .spacing(8)
        .width(Length::Fill)
        .wrap(),
        row![
            field(
                "目标色相 target.h_deg",
                &form.target_h_deg,
                ColorField::TargetHDeg
            ),
            field("目标饱和度 target.s", &form.target_s, ColorField::TargetS)
        ]
        .spacing(8)
        .width(Length::Fill)
        .wrap(),
        row![field(
            "目标明度 target.v",
            &form.target_v,
            ColorField::TargetV
        )]
        .spacing(8)
        .width(Length::Fill)
        .wrap(),
        style::muted("HSV 容差"),
        row![
            style::compact_action(
                "简化",
                (!disabled).then_some(mode_message(ToleranceEditMode::Simplified))
            ),
            style::compact_action(
                "详细",
                (!disabled).then_some(mode_message(ToleranceEditMode::Detailed))
            ),
            style::muted(match form.tolerance_percent_state {
                TolerancePercentState::Mapped(percent) => format!("当前容错度：{percent}%"),
                TolerancePercentState::Custom => "当前容错度：自定义".into(),
            }),
        ]
        .spacing(6)
        .width(Length::Fill)
        .align_y(iced::Alignment::Center)
        .wrap(),
        match form.tolerance_edit_mode {
            ToleranceEditMode::Simplified => {
                let slider: Element<'a, Message> =
                    iced::widget::slider(0..=100, slider_percent, percent_message).into();
                column![
                    slider,
                    iced::widget::text_input("整数 0..100", &form.tolerance_percent_input.text)
                        .on_input_maybe((!disabled).then_some(input_message)),
                    style::error(form.tolerance_percent_input.error.unwrap_or("")),
                ]
                .spacing(4)
                .width(Length::Fill)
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
                    )
                ]
                .spacing(8)
                .width(Length::Fill)
                .wrap(),
                row![field(
                    "容差明度 tolerance.v",
                    &form.tolerance_v,
                    ColorField::ToleranceV
                )]
                .spacing(8)
                .width(Length::Fill)
                .wrap(),
            ]
            .spacing(4)
            .width(Length::Fill),
        },
    ]
    .spacing(6)
    .width(Length::Fill)
}

fn decision_rule_view<'a>(
    rule: &'a DecisionRuleForm,
    selected_path: &'a [usize],
    snapshot: &'a crate::app_controller::snapshot::DraftConfigSnapshot,
    catalog: Option<&'a crate::scheme::OperatorEditorCatalog>,
    locked: bool,
) -> iced::widget::Column<'a, Message> {
    let mut view = column![
        style::muted("判定规则"),
        row![
            style::compact_action(
                "始终通过",
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysPass))
            ),
            style::compact_action(
                "始终不通过",
                (!locked).then_some(Message::SetDecisionRule(DecisionRuleForm::AlwaysFail))
            ),
            style::compact_action(
                "表达式",
                (!locked).then(|| Message::SetDecisionRule(DecisionRuleForm::Expression(
                    ExpressionNodeForm::default()
                )))
            ),
        ]
        .spacing(8)
        .wrap(),
    ]
    .spacing(16)
    .width(Length::Fill);
    match rule {
        DecisionRuleForm::AlwaysPass => view.push(style::muted("当前规则：始终通过")),
        DecisionRuleForm::AlwaysFail => view.push(style::muted("当前规则：始终不通过")),
        DecisionRuleForm::Expression(root) => {
            view = view
                .push(style::muted("当前规则：表达式"))
                .push(expression_tree_view(
                    root,
                    vec![],
                    selected_path,
                    locked,
                    None,
                ))
                .push(selected_node_editor(
                    root,
                    selected_path,
                    snapshot,
                    catalog,
                    locked,
                ))
                .push(style::primary_action(
                    "修改判定规则",
                    (!locked).then_some(Message::SubmitDecisionRule),
                ));
            view
        }
    }
}

fn expression_tree_view<'a>(
    node: &'a ExpressionNodeForm,
    path: Vec<usize>,
    selected_path: &[usize],
    locked: bool,
    remove: Option<(Message, bool)>,
) -> iced::widget::Column<'a, Message> {
    let selected = path == selected_path;
    let mut actions = row![style::choice_action(
        if selected { "已选中" } else { "选择" },
        (!locked).then(|| Message::SelectExpressionNode(path.clone())),
        selected,
    )]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    if let Some((message, enabled)) = remove {
        actions = actions.push(style::compact_action(
            "移除",
            (!locked && enabled).then_some(message),
        ));
    }
    let header = row![style::body(node.summary()), actions]
        .spacing(16)
        .align_y(iced::Alignment::Center)
        .wrap();
    let mut view = column![header].spacing(10);
    let mut children = column![].spacing(8);
    match node {
        ExpressionNodeForm::Not(operand) => {
            let mut child = path;
            child.push(0);
            children = children.push(expression_tree_view(
                operand,
                child,
                selected_path,
                locked,
                None,
            ));
        }
        ExpressionNodeForm::And(operands) | ExpressionNodeForm::Or(operands) => {
            for (index, operand) in operands.iter().enumerate() {
                let mut child = path.clone();
                child.push(index);
                children = children.push(expression_tree_view(
                    operand,
                    child,
                    selected_path,
                    locked,
                    Some((
                        Message::RemoveExpressionOperand {
                            parent: path.clone(),
                            index,
                        },
                        operands.len() > 2,
                    )),
                ));
            }
            children = children.push(style::compact_action(
                "＋ 添加操作数",
                (!locked && operands.len() < 64)
                    .then(|| Message::AddExpressionOperand(path.clone())),
            ));
        }
        ExpressionNodeForm::Compare { left, right, .. } => {
            let mut left_path = path.clone();
            left_path.push(0);
            let mut right_path = path;
            right_path.push(1);
            children = children
                .push(expression_tree_view(
                    left,
                    left_path,
                    selected_path,
                    locked,
                    None,
                ))
                .push(expression_tree_view(
                    right,
                    right_path,
                    selected_path,
                    locked,
                    None,
                ));
        }
        ExpressionNodeForm::Literal { .. } | ExpressionNodeForm::StageOutputRef { .. } => {}
    }
    if !matches!(
        node,
        ExpressionNodeForm::Literal { .. } | ExpressionNodeForm::StageOutputRef { .. }
    ) {
        view = view.push(container(children).padding(iced::Padding::ZERO.left(16)));
    }
    // 边框包围整棵子树，标明当前选中的表达式层级。
    if selected {
        return column![
            container(view)
                .style(style::selection_outline_style)
                .padding(SELECTION_OUTLINE_PADDING)
        ];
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
        return column![style::muted("选中的节点已不存在")];
    };
    let kinds = column![
        row![
            kind_button("字面量", ExpressionNodeKind::Literal, locked),
            kind_button("阶段输出", ExpressionNodeKind::StageOutputRef, locked),
            kind_button("非", ExpressionNodeKind::Not, locked),
        ]
        .spacing(8)
        .wrap(),
        row![
            kind_button("与", ExpressionNodeKind::And, locked),
            kind_button("或", ExpressionNodeKind::Or, locked),
            kind_button("比较", ExpressionNodeKind::Compare, locked),
        ]
        .spacing(8)
        .wrap(),
    ]
    .spacing(8);
    let editor: Element<'a, Message> = match node {
        ExpressionNodeForm::Literal { value, .. } => column![
            row![
                style::compact_action(
                    "Bool",
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Bool))
                ),
                style::compact_action(
                    "Int64",
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Int64))
                ),
                style::compact_action(
                    "Float64",
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::Float64))
                ),
                style::compact_action(
                    "String",
                    (!locked).then_some(Message::SetLiteralKind(expression::LiteralKind::String))
                ),
            ]
            .spacing(3)
            .wrap(),
            disableable_input("字面量值", value, Message::EditExpressionValue, locked),
        ]
        .spacing(6)
        .width(Length::Fill)
        .into(),
        ExpressionNodeForm::StageOutputRef { reference } => catalog.map_or_else(
            || style::muted("正在等待表达式引用目录…").into(),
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
            style::muted(format!("比较运算符：{operator:?}")),
            row![
                compare_button("Eq", crate::scheme::ComparisonOperator::Eq, locked),
                compare_button("Ne", crate::scheme::ComparisonOperator::Ne, locked),
                compare_button("Lt", crate::scheme::ComparisonOperator::Lt, locked),
                compare_button("Le", crate::scheme::ComparisonOperator::Le, locked),
                compare_button("Gt", crate::scheme::ComparisonOperator::Gt, locked),
                compare_button("Ge", crate::scheme::ComparisonOperator::Ge, locked),
            ]
            .spacing(3)
            .wrap()
        ]
        .spacing(6)
        .width(Length::Fill)
        .into(),
        ExpressionNodeForm::Not(_) => style::muted("Not 包含一个子节点").into(),
        ExpressionNodeForm::And(values) | ExpressionNodeForm::Or(values) => {
            style::muted(format!("{} 个操作数", values.len())).into()
        }
    };
    column![style::muted("选中节点 · 节点类型"), kinds, editor,]
        .spacing(12)
        .width(Length::Fill)
}

fn kind_button(
    label: &str,
    kind: ExpressionNodeKind,
    locked: bool,
) -> iced::widget::Button<'_, Message> {
    style::action(
        label,
        (!locked).then_some(Message::ReplaceExpressionNode(kind)),
    )
}

fn compare_button(
    label: &str,
    operator: crate::scheme::ComparisonOperator,
    locked: bool,
) -> iced::widget::Button<'_, Message> {
    style::compact_action(
        label,
        (!locked).then_some(Message::SetComparisonOperator(operator)),
    )
}
