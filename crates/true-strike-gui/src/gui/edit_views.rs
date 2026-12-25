use super::*;
use crate::{
    app_controller::snapshot::DraftConfigSnapshot,
    scheme::{ComparisonOperator, OperatorEditorCatalog},
};
use expression::{ExpressionNodeForm as Node, ExpressionNodeKind as Kind, LiteralKind};
use iced::widget::{Column, Row, column, hover, responsive, row, stack, tooltip};
use reference_candidates::{ReferenceStatus, reference_channel, reference_status_at};
use style::controls::{self, Badge, Icon};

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
                    row![
                        style::section_title("整件判定"),
                        style::primary_action(
                            "提交判定规则",
                            (!locked).then_some(Message::SubmitDecisionRule),
                        ),
                    ]
                    .spacing(8)
                    .align_y(iced::Center),
                    style::muted(format!("草稿 · {draft}")),
                    if dirty {
                        style::controls::badge("未提交修改", style::controls::Badge::Pending)
                    } else {
                        style::controls::badge("与草稿一致", style::controls::Badge::Neutral)
                    }
                ]
                .spacing(8)
                .align_y(iced::Center)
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
                controls::panel_with_optional_footer(
                    header,
                    column![modes.wrap(), content].spacing(12),
                    None,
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

fn operand_prefix(parent: &Node, index: usize) -> &'static str {
    match parent {
        Node::Compare { .. } if index == 0 => "左操作数 · ",
        Node::Compare { .. } => "右操作数 · ",
        _ => "",
    }
}

const LOCKED: &str = "操作正在进行，暂不能编辑判定规则";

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

fn operand_button(
    icon: Icon,
    hint: &str,
    action: Result<Message, &'static str>,
) -> Element<'static, Message> {
    match action {
        Ok(message) => controls::icon_button(icon, hint, Some(message)),
        Err(reason) => controls::icon_button(icon, reason, None),
    }
}

fn inline_actions<'a, R: iced::advanced::Renderer + 'a>(
    label: Element<'a, Message, iced::Theme, R>,
    actions: Vec<Element<'a, Message, iced::Theme, R>>,
    selected: bool,
) -> Element<'a, Message, iced::Theme, R> {
    // Keep the action strip inside this row's hit area, never over its text or children.
    let reserved = controls::ICON_SIZE * actions.len() as f32;
    let base = container(label).padding(iced::Padding::ZERO.right(reserved));
    let top = container(Row::with_children(actions))
        .align_right(Length::Fill)
        .center_y(Length::Fill);
    if selected {
        container(stack![base, top])
            .style(style::selection_outline_style)
            .into()
    } else {
        hover(base, top)
    }
}

impl<'a> ExpressionView<'a> {
    fn view(&self, width: f32) -> Element<'a, Message> {
        fn depth(node: &Node) -> usize {
            node.children().map(depth).max().map_or(0, |d| d + 1)
        }

        const GUTTER: f32 = 16.0;
        let content_width = width - 2.0 * controls::PANEL_PADDING[1];
        let side_by_side = content_width >= 2.0 * 320.0 + GUTTER;
        let tree_width = if side_by_side {
            (content_width - GUTTER) / 2.0
        } else {
            content_width
        };
        // Reserve both icons and 144px for text, or most of the remaining space on narrow rows.
        let text_width = (tree_width - 2.0 * controls::ICON_SIZE).max(0.0);
        let budget = text_width - (text_width * 0.75).min(144.0);
        let indent = (budget / depth(self.root).max(1) as f32).min(24.0);
        let tree = column![
            style::section_title("结构"),
            self.tree(self.root, vec![], "", indent)
        ]
        .spacing(8)
        .width(Length::Fill);
        let editor = self.editor();
        if side_by_side {
            row![tree, editor].spacing(GUTTER).into()
        } else {
            // Keep the editor in slot 1 across Tree::diff so literal focus survives.
            column![tree.push(style::controls::separator()), editor]
                .spacing(12)
                .into()
        }
    }

    fn reference_label(
        &self,
        reference: &expression::StageOutputRefForm,
        path: &[usize],
    ) -> (String, String) {
        let status = reference_status_at(self.snapshot, self.catalog, self.root, path, reference);
        let channel_id = reference_channel(self.snapshot, reference);
        let channel = self
            .snapshot
            .channels
            .iter()
            .find(|c| Some(&c.channel_id) == channel_id);
        let stage = channel.and_then(|c| {
            c.stages
                .iter()
                .find(|s| Some(&s.stage_id) == reference.stage_id.as_ref())
        });
        let operator = stage.map_or("未知", |s| {
            self.catalog
                .entry(&s.operator_id)
                .map_or(s.operator_id.as_str(), |e| e.display_name.as_str())
        });
        let details = format!(
            "通道 ID：{}\n阶段 ID：{}\n阶段类型：{operator}",
            channel_id.map_or("未知", |id| id.as_str()),
            reference.stage_id.as_ref().map_or("未选", |id| id.as_str())
        );
        let channel_name = channel.map_or("未知通道", |c| c.display_name.as_str());
        let stage_name = stage.map_or("未知阶段", |s| s.display_name.as_str());
        let field = reference
            .field_id
            .as_ref()
            .map_or("尚未选择字段", |id| id.as_str());
        let label = match status {
            ReferenceStatus::StageUnselected { .. } if channel_id.is_none() => {
                "阶段输出 · 尚未选择通道".into()
            }
            ReferenceStatus::StageUnselected { .. } => format!("{channel_name} › 尚未选择阶段"),
            ReferenceStatus::Valid { .. } | ReferenceStatus::FieldUnselected { .. } => {
                format!("{channel_name} › {stage_name} › {field}")
            }
            _ => format!("⚠ 引用失效 · {channel_name} › {stage_name} › {field}"),
        };
        (label, details)
    }

    fn add(&self, path: &[usize], count: usize) -> Result<Message, &'static str> {
        if self.locked {
            return Err(LOCKED);
        }
        if count >= 64 {
            return Err("与、或节点最多允许 64 个操作数");
        }
        Ok(Message::AddExpressionOperand(path.to_vec()))
    }

    fn remove(&self, path: &[usize]) -> Result<Message, &'static str> {
        if self.locked {
            return Err(LOCKED);
        }
        let (&index, parent) = path.split_last().ok_or("根节点不能移除")?;
        let Some(Node::And(items) | Node::Or(items)) = self.root.node(parent) else {
            return Err("父节点的操作数数量固定，不能移除");
        };
        if items.len() <= 2 {
            return Err("与、或节点至少保留 2 个操作数");
        }
        Ok(Message::RemoveExpressionOperand {
            parent: parent.to_vec(),
            index,
        })
    }

    fn header(&self, node: &Node, path: &[usize], prefix: &str) -> Element<'a, Message> {
        let selected = path == self.selected;
        let mut hint = None;
        let content: Element<'_, Message> = match node {
            Node::Not(_) => controls::badge(format!("{prefix}非 · 取反"), Badge::Not).into(),
            Node::And(_) => controls::badge(format!("{prefix}与 · 全部满足"), Badge::And).into(),
            Node::Or(_) => controls::badge(format!("{prefix}或 · 满足任一项"), Badge::Or).into(),
            Node::Literal { kind, value } => style::body(format!("{prefix}{kind:?} · {value:?}"))
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .into(),
            Node::Compare { operator, .. } => style::body(format!(
                "{prefix}比较 · {}",
                OPERATORS.iter().find(|(op, _)| op == operator).unwrap().1
            ))
            .into(),
            Node::StageOutputRef { reference } => {
                let (label, details) = self.reference_label(reference, path);
                hint = Some(details);
                style::body(format!("{prefix}{label}"))
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .into()
            }
        };
        let select = controls::selectable_row(content, selected)
            .on_press_maybe((!self.locked).then(|| Message::SelectExpressionNode(path.to_vec())));
        let label: Element<'_, Message> = match hint {
            Some(details) => tooltip(select, style::caption(details), tooltip::Position::Top)
                .style(style::panel_style)
                .into(),
            None => select.into(),
        };
        let mut actions = Vec::with_capacity(2);
        if let Node::And(items) | Node::Or(items) = node {
            actions.push(operand_button(
                Icon::Expand,
                "添加操作数",
                self.add(path, items.len()),
            ));
        }
        actions.push(operand_button(Icon::Collapse, "移除", self.remove(path)));
        inline_actions(label, actions, selected)
    }

    fn tree(
        &self,
        node: &Node,
        path: Vec<usize>,
        prefix: &str,
        indent: f32,
    ) -> Column<'a, Message> {
        let mut tree = column![self.header(node, &path, prefix)].spacing(4);
        for (index, child) in node.children().enumerate() {
            let mut child_path = path.clone();
            child_path.push(index);
            let subtree = self.tree(child, child_path, operand_prefix(node, index), indent);
            tree = tree.push(container(subtree).padding(iced::Padding::ZERO.left(indent)));
        }
        tree
    }

    fn editor(&self) -> Column<'a, Message> {
        let Some(node) = self.root.node(self.selected) else {
            return column![style::error("节点已不存在，请重新选择")];
        };
        let mut path = String::new();
        for depth in 0..=self.selected.len() {
            let current = self.root.node(&self.selected[..depth]).unwrap();
            path.push_str(match current {
                Node::And(_) => "与",
                Node::Or(_) => "或",
                Node::Not(_) => "非",
                Node::Compare { .. } => "比较",
                Node::Literal { .. } => "字面量",
                Node::StageOutputRef { .. } => "阶段输出",
            });
            if let Some(&index) = self.selected.get(depth) {
                path.push_str(" › ");
                path.push_str(operand_prefix(current, index));
            }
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

#[cfg(debug_assertions)]
#[test]
fn inline_actions_reserve_space_and_route_clicks_to_their_own_row() {
    use iced::{
        Event, Point, Rectangle, Size,
        advanced::{Layout, Shell, clipboard, layout::Limits, widget::Tree},
        mouse,
        widget::{Space, button},
    };
    for selected in [false, true] {
        let header = |index| {
            let select = button(Space::new().width(160).height(32))
                .padding(0)
                .on_press(Message::SelectExpressionNode(vec![index]));
            let action = |icon, message| {
                button(Element::new(icon))
                    .padding(0)
                    .width(controls::ICON_SIZE)
                    .height(controls::ICON_SIZE)
                    .on_press(message)
                    .into()
            };
            inline_actions::<()>(
                select.into(),
                vec![
                    action(Icon::Expand, Message::AddExpressionOperand(vec![index])),
                    action(
                        Icon::Collapse,
                        Message::RemoveExpressionOperand {
                            parent: vec![],
                            index,
                        },
                    ),
                ],
                selected,
            )
        };
        let mut view: Element<'_, Message, iced::Theme, ()> = column![header(0), header(1)].into();
        let mut tree = Tree::new(&view);
        let widget = view.as_widget_mut();
        let size = Size::new(180., 64.);
        let layout = widget.layout(&mut tree, &(), &Limits::new(Size::ZERO, size));
        assert_eq!(layout.size(), size);
        let mut messages = vec![];
        for x in [115., 132., 164.] {
            let position = Point::new(x, 48.);
            for event in [
                mouse::Event::CursorMoved { position },
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                widget.update(
                    &mut tree,
                    &Event::Mouse(event),
                    Layout::new(&layout),
                    mouse::Cursor::Available(position),
                    &(),
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &Rectangle::with_size(size),
                );
            }
        }
        assert!(
            matches!(messages.as_slice(), [Message::SelectExpressionNode(a), Message::AddExpressionOperand(b), Message::RemoveExpressionOperand { parent, index: 1 }] if a == &[1] && b == &[1] && parent.is_empty())
        );
    }
}

#[test]
fn operand_actions_enforce_arity_and_lock_on_the_target_path() {
    let root = Node::And(vec![
        Node::Or(vec![Node::default(); 2]),
        Node::default(),
        Node::Not(Box::default()),
    ]);
    let mut view = ExpressionView {
        root: &root,
        selected: &[1],
        snapshot: &update_tests::draft_with_shape(),
        catalog: &OperatorEditorCatalog::from_entries_for_test(vec![]),
        locked: false,
    };
    assert!(
        matches!(view.remove(&[0]), Ok(Message::RemoveExpressionOperand {parent, index: 0}) if parent.is_empty())
    );
    assert!(view.remove(&[]).unwrap_err().contains("根"));
    assert!(view.remove(&[0, 1]).unwrap_err().contains("2"));
    assert!(view.remove(&[2, 0]).unwrap_err().contains("固定"));
    assert!(matches!(view.add(&[0], 63), Ok(Message::AddExpressionOperand(path)) if path == [0]));
    assert!(view.add(&[0], 64).unwrap_err().contains("64"));
    view.locked = true;
    assert_eq!(view.add(&[0], 2).unwrap_err(), LOCKED);
    assert_eq!(view.remove(&[0]).unwrap_err(), LOCKED);
}

#[test]
fn reference_label_keeps_ids_in_details_and_marks_disabled_stages() {
    let catalog = OperatorEditorCatalog::from_registry(&crate::scheme::OperatorRegistry::formal(
        crate::config::INSPECTION_CANCELLATION_GRACE_PERIOD,
    ));
    let mut snapshot = update_tests::draft_with_shape();
    snapshot.channels[0].display_name = "左端".into();
    let reference = expression::StageOutputRefForm {
        pending_channel_id: None,
        stage_id: Some(snapshot.channels[0].stages[0].stage_id.clone()),
        field_id: Some(crate::domain::id::DecisionFieldId::new("matched").unwrap()),
    };
    let root = Node::StageOutputRef {
        reference: reference.clone(),
    };
    for enabled in [true, false] {
        snapshot.channels[0].stages[0].enabled = enabled;
        let view = ExpressionView {
            root: &root,
            selected: &[],
            snapshot: &snapshot,
            catalog: &catalog,
            locked: false,
        };
        let (label, details) = view.reference_label(&reference, &[]);
        assert_eq!(label.contains("引用失效"), !enabled);
        assert_eq!(
            label.trim_start_matches("⚠ 引用失效 · "),
            "左端 › Original › matched"
        );
        let channel = &snapshot.channels[0];
        let operator = &catalog
            .entry(&channel.stages[0].operator_id)
            .unwrap()
            .display_name;
        assert_eq!(
            details,
            format!(
                "通道 ID：{}\n阶段 ID：shape\n阶段类型：{operator}",
                channel.channel_id.as_str()
            )
        );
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
