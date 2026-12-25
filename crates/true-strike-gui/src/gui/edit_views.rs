use super::*;
use crate::{
    app_controller::snapshot::DraftConfigSnapshot,
    scheme::{ComparisonOperator, OperatorEditorCatalog},
};
use expression::{ExpressionNodeForm as Node, ExpressionNodeKind as Kind, LiteralKind};
use iced::widget::{Column, Row, column, responsive, row};
use reference_candidates::{ReferenceStatus, reference_status_at};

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
        layout::Panel::Feedback => result_views::feedback_view(shell, screen),
        layout::Panel::Channels => channels::view(shell, screen, locked),
        layout::Panel::Observation => observation::preview_panel(shell, screen),
        layout::Panel::Stages => {
            stage_panel::view(shell, form, selected_index, catalog, locked, screen)
        }
        layout::Panel::Decision => {
            let Some(catalog) = catalog else {
                return style::muted("正在等待表达式引用目录…").into();
            };
            let dirty = workspace::dirty(shell).contains(&workspace::Unit::Decision);
            // Measure the panel itself, outside the scrollable body.
            responsive(move |size| {
                let rule = &form.decision_rule;
                let draft = match screen.draft.decision_rule {
                    crate::scheme::DecisionRule::AlwaysPass => "始终通过",
                    crate::scheme::DecisionRule::AlwaysFail => "始终不通过",
                    crate::scheme::DecisionRule::Expression(_) => "表达式",
                };
                let header = row![
                    style::section_title("整件判定"),
                    style::muted(format!("草稿 · {draft}")),
                    if dirty {
                        style::controls::badge("未提交修改", style::controls::Badge::Pending)
                    } else {
                        style::controls::badge("与草稿一致", style::controls::Badge::Neutral)
                    }
                ]
                .spacing(8)
                .wrap();
                let mut modes = Row::new().spacing(4);
                for (label, next) in [
                    ("始终通过", DecisionRuleForm::AlwaysPass),
                    ("始终不通过", DecisionRuleForm::AlwaysFail),
                    ("表达式", DecisionRuleForm::Expression(Node::default())),
                ] {
                    let selected = std::mem::discriminant(rule) == std::mem::discriminant(&next);
                    modes = modes.push(style::choice_action(
                        label,
                        (!locked && !selected).then_some(Message::SetDecisionRule(next)),
                        selected,
                    ));
                }
                let content: Element<'_, Message> = match rule {
                    DecisionRuleForm::AlwaysPass => {
                        style::body("始终通过：整件执行成功后，阶段不匹配也会判为合格。").into()
                    }
                    DecisionRuleForm::AlwaysFail => {
                        style::body("始终不通过：整件执行成功后，阶段全部匹配也会判为不合格。")
                            .into()
                    }
                    DecisionRuleForm::Expression(root) => ExpressionView {
                        root,
                        selected: &shell.selected_expression_path,
                        snapshot: &screen.draft,
                        catalog,
                        locked,
                    }
                    .view(size.width),
                };
                style::controls::fixed_panel(
                    header,
                    column![modes.wrap(), content].spacing(12),
                    style::primary_action(
                        "提交判定规则",
                        (!locked).then_some(Message::SubmitDecisionRule),
                    ),
                )
            })
            .into()
        }
    }
}

struct ExpressionView<'a> {
    root: &'a Node,
    selected: &'a [usize],
    snapshot: &'a DraftConfigSnapshot,
    catalog: &'a OperatorEditorCatalog,
    locked: bool,
}

fn operand_label(parent: &Node, index: usize) -> String {
    match parent {
        Node::Compare { .. } if index == 0 => "左操作数".into(),
        Node::Compare { .. } => "右操作数".into(),
        Node::Not(_) => "操作数".into(),
        _ => format!("第 {} 项", index + 1),
    }
}

const OPERATORS: [(ComparisonOperator, &str); 6] = {
    use ComparisonOperator::*;
    [
        (Eq, "="),
        (Ne, "≠"),
        (Lt, "<"),
        (Le, "≤"),
        (Gt, ">"),
        (Ge, "≥"),
    ]
};

impl<'a> ExpressionView<'a> {
    fn view(&self, width: f32) -> Element<'a, Message> {
        let tree = column![
            style::section_title("结构"),
            self.tree(self.root, vec![], "根".into())
        ]
        .spacing(8)
        .width(Length::Fill);
        let editor = self.editor();
        // Allow two 320px columns plus panel padding and gutter.
        if width >= 688.0 {
            row![tree, editor].spacing(16).into()
        } else {
            // Keep the editor in slot 1 across Tree::diff so literal focus survives.
            column![tree.push(style::controls::separator()), editor]
                .spacing(12)
                .into()
        }
    }

    fn summary(&self, node: &Node, path: &[usize]) -> String {
        match node {
            Node::Literal { kind, value } => format!("{kind:?} · {value:?}"),
            Node::Not(_) => "非 · 取反".into(),
            Node::And(_) => "与 · 全部满足".into(),
            Node::Or(_) => "或 · 满足任一项".into(),
            Node::Compare { operator, .. } => format!(
                "比较 · {}",
                OPERATORS.iter().find(|(op, _)| op == operator).unwrap().1
            ),
            Node::StageOutputRef { reference } => {
                let status =
                    reference_status_at(self.snapshot, self.catalog, self.root, path, reference);
                match &status {
                    ReferenceStatus::Valid { candidate }
                    | ReferenceStatus::TypeMismatch { candidate } => format!(
                        "{}{} ({}) › {} ({}) › {}",
                        if matches!(status, ReferenceStatus::TypeMismatch { .. }) {
                            "⚠ 引用失效 · "
                        } else {
                            ""
                        },
                        candidate.channel_display_name,
                        candidate.channel_id.as_str(),
                        candidate.stage_display_name,
                        candidate.stage_id.as_str(),
                        candidate.field_id.as_str()
                    ),
                    ReferenceStatus::StageUnselected { .. } => "阶段输出 · 尚未选择阶段".into(),
                    ReferenceStatus::FieldUnselected { stage_id } => {
                        format!("{} › 尚未选择字段", stage_id.as_str())
                    }
                    _ => format!(
                        "⚠ 引用失效 · {} › {}",
                        reference.stage_id.as_ref().map_or("未选", |id| id.as_str()),
                        reference.field_id.as_ref().map_or("未选", |id| id.as_str())
                    ),
                }
            }
        }
    }

    fn tree(&self, node: &Node, path: Vec<usize>, position: String) -> Column<'a, Message> {
        let selected = path == self.selected;
        let label = format!("{position} · {}", self.summary(node, &path));
        let mut header = row![style::choice_action(
            label,
            (!self.locked).then(|| Message::SelectExpressionNode(path.clone())),
            selected
        )]
        .spacing(4);
        if let Some((&index, parent)) = path.split_last()
            && let Some(Node::And(items) | Node::Or(items)) = self.root.node(parent)
        {
            header = header.push(style::compact_action(
                "移除",
                (!self.locked && items.len() > 2).then(|| Message::RemoveExpressionOperand {
                    parent: parent.to_vec(),
                    index,
                }),
            ));
        }
        let mut tree = column![header.wrap()].spacing(4);
        for (index, child) in node.children().enumerate() {
            let mut child_path = path.clone();
            child_path.push(index);
            let subtree = self.tree(child, child_path, operand_label(node, index));
            // Cap indentation so deep nodes remain usable in narrow panels.
            let indent = if path.len() < 6 { 12.0 } else { 0.0 };
            tree = tree.push(container(subtree).padding(iced::Padding::ZERO.left(indent)));
        }
        if let Node::And(items) | Node::Or(items) = node {
            tree = tree.push(style::compact_action(
                "＋ 添加操作数",
                (!self.locked && items.len() < 64).then_some(Message::AddExpressionOperand(path)),
            ));
        }
        if selected {
            column![
                container(tree)
                    .style(style::selection_outline_style)
                    .padding(4)
            ]
        } else {
            tree
        }
    }

    fn editor(&self) -> Column<'a, Message> {
        let Some(node) = self.root.node(self.selected) else {
            return column![style::error("节点已不存在，请重新选择")];
        };
        let mut path = String::from("根");
        for (depth, &index) in self.selected.iter().enumerate() {
            let parent = self.root.node(&self.selected[..depth]).unwrap();
            path.push_str(" › ");
            path.push_str(&operand_label(parent, index));
        }
        let mut kinds = Row::new().spacing(4);
        for (label, kind) in [
            ("字面量", Kind::Literal),
            ("阶段输出", Kind::StageOutputRef),
            ("非", Kind::Not),
            ("与", Kind::And),
            ("或", Kind::Or),
            ("比较", Kind::Compare),
        ] {
            let active = node.kind() == kind;
            kinds = kinds.push(style::choice_action(
                label,
                (!self.locked && !active).then_some(Message::ReplaceExpressionNode(kind)),
                active,
            ));
        }
        let mut editor = column![
            style::section_title(format!("当前节点 · {path}")),
            style::muted("节点类型"),
            kinds.wrap()
        ]
        .spacing(8)
        .width(Length::Fill);
        if node.children().next().is_some() {
            editor = editor.push(style::muted("切换类型会替换当前节点及其所有子节点。"));
        }
        match node {
            Node::Literal { kind, value } => {
                let mut types = Row::new().spacing(4);
                for next in [
                    LiteralKind::Bool,
                    LiteralKind::Int64,
                    LiteralKind::Float64,
                    LiteralKind::String,
                ] {
                    types = types.push(style::choice_action(
                        format!("{next:?}"),
                        (!self.locked).then_some(Message::SetLiteralKind(next)),
                        *kind == next,
                    ));
                }
                editor.push(
                    row![
                        column![style::muted("类型"), types.wrap()].width(Length::Fill),
                        operator_editor::labeled_input(
                            "字面量值",
                            value,
                            Message::EditExpressionValue,
                            self.locked
                        )
                    ]
                    .spacing(8),
                )
            }
            Node::StageOutputRef { reference } => {
                editor.push(expression_reference_view::stage_output_ref_view(
                    reference,
                    self.root,
                    self.selected,
                    self.snapshot,
                    self.catalog,
                    self.locked,
                ))
            }
            Node::Compare { operator, .. } => {
                let mut ops = Row::new().spacing(4);
                for (op, label) in OPERATORS {
                    ops = ops.push(style::choice_action(
                        label,
                        (!self.locked).then_some(Message::SetComparisonOperator(op)),
                        *operator == op,
                    ));
                }
                editor.push(style::muted("比较运算符")).push(ops.wrap())
            }
            Node::Not(_) => editor.push(style::muted("对一个操作数取反")),
            Node::And(items) | Node::Or(items) => {
                editor.push(style::muted(format!("{} 个操作数（2–64）", items.len())))
            }
        }
    }
}

#[test]
fn literal_input_keeps_focus_across_expression_breakpoint() {
    use iced::advanced::widget::Tree;
    use update_tests::{draft_with_shape, first_input};
    let root = Node::And(vec![Node::default(), Node::default()]);
    let snapshot = draft_with_shape();
    let catalog = OperatorEditorCatalog::from_entries_for_test(vec![]);
    let panel = ExpressionView {
        root: &root,
        selected: &[1],
        snapshot: &snapshot,
        catalog: &catalog,
        locked: false,
    };
    let mut tree = Tree::new(panel.view(688.0));
    first_input(&mut tree).unwrap().focus();
    for width in [687.0, 688.0] {
        tree.diff(panel.view(width));
        assert!(
            first_input(&mut tree).unwrap().is_focused(),
            "width {width}"
        );
    }
}
