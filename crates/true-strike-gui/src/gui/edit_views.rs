use super::*;
use iced::widget::{column, row, scrollable};

/// Space between the selected node subtree and its outline.
const SELECTION_OUTLINE_PADDING: f32 = 4.0;

pub(super) fn body<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    panel: layout::Panel,
) -> Element<'a, Message> {
    let locked = operator_editor::editor_locked(shell);
    let catalog = shell.started.as_ref().map(|r| r._editor_catalog.as_ref());
    let Some(form) = &shell.edit_form else {
        return style::muted("正在等待完整草稿信息…").into();
    };
    let selected_index = shell
        .stage_selection
        .selected()
        .and_then(|id| form.stages.iter().position(|s| &s.stage_id == id));
    match panel {
        layout::Panel::Feedback => scrollable(column![
            style::error(shell.edit_error.as_ref().map_or("", |e| e.message.as_str())),
            result_views::presentation_view(shell)
        ])
        .height(Length::Fill)
        .into(),
        layout::Panel::Channels => channels::view(shell, screen, locked),
        layout::Panel::Observation => preview_panel(shell, screen, locked),
        layout::Panel::Stages => {
            stage_panel::view(shell, form, selected_index, catalog, locked, screen)
        }
        layout::Panel::Decision => style::controls::fixed_panel(
            style::section_title("整件判定"),
            decision_rule_view(
                &form.decision_rule,
                &shell.selected_expression_path,
                &screen.draft,
                catalog,
                locked,
            ),
            style::primary_action(
                "提交判定规则",
                (!locked).then_some(Message::SubmitDecisionRule),
            ),
        ),
    }
}

fn preview_panel<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    locked: bool,
) -> Element<'a, Message> {
    let live = shell.workspace.live.as_ref();
    if shell.workspace.view_candidate {
        if let Some(candidate) = shell.shape_authoring.candidate() {
            return candidate_view(
                candidate.channel_id(),
                candidate.token().frame_id().get(),
                roi::shape_candidate_preview(candidate),
            );
        }
        if let Some(candidate) = shell.color_extraction.candidate() {
            return candidate_view(
                candidate.channel_id(),
                candidate.token().frame_id().get(),
                roi::preview(
                    Some(frames::preview_frame_image(candidate.source_frame())),
                    Some((
                        candidate.stage_id().clone(),
                        candidate.source_roi.into(),
                        true,
                    )),
                    None,
                    false,
                    false,
                ),
            );
        }
    }
    let editing = live.is_some()
        && live == shell.edit_channel.as_ref()
        && (!shell.workspace.new_stage || shell.new_stage_editor.is_some());
    let image = live
        .and_then(|id| shell.previews.get(id))
        .and_then(|p| p.image.clone());
    let mut choices = row![].spacing(4);
    for c in &screen.draft.channels {
        choices = choices.push(style::choice_action(
            c.display_name.clone(),
            Some(Message::Workspace(workspace::Action::Live(
                c.channel_id.clone(),
            ))),
            live == Some(&c.channel_id),
        ));
    }
    column![
        choices.wrap(),
        style::section_title(format!(
            "实时 · {}{}",
            live.map_or("未选择通道", ChannelId::as_str),
            if editing { "" } else { " · 只读" }
        )),
        roi::preview(
            image,
            editing
                .then(|| roi::preview_authoritative_roi(
                    screen,
                    shell.edit_channel.as_ref(),
                    shell.stage_selection.selected(),
                    shell.new_stage_editor
                ))
                .flatten(),
            if editing {
                shell.roi_selection.temporary_rect()
            } else {
                None
            },
            editing && !locked && shell.leave_state.is_none(),
            shell.roi_selection.is_dragging()
        )
    ]
    .spacing(8)
    .height(Length::Fill)
    .into()
}

fn candidate_view<'a>(
    channel: &ChannelId,
    frame: impl std::fmt::Display,
    image: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![
        style::section_title(format!(
            "候选 · {} · 固定帧 #{frame} · 只读",
            channel.as_str()
        )),
        style::action(
            "返回实时",
            Some(Message::Workspace(workspace::Action::ViewCandidate(false)))
        ),
        image.into()
    ]
    .spacing(6)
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
