//! One stage target, one scrolling editor, one fixed action area.
use super::*;
use iced::widget::{button, column, row};
use operator_editor::OperatorEditorKind as Kind;
use style::controls::{Badge, Icon, badge, icon_button};
use workspace::Action;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    List,
    Basic,
    Region,
    Target,
    Template,
    Motion,
    Tolerance,
}

impl Section {
    fn expanded(self, shell: &Shell) -> bool {
        let default_open = self != Self::List;
        default_open ^ shell.workspace.stage_sections.contains(&self)
    }
    pub(super) fn view<'a>(
        self,
        shell: &Shell,
        title: &str,
        summary: impl Into<String>,
        content: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let expanded = self.expanded(shell);
        style::controls::section(
            title,
            Message::Workspace(Action::ToggleSection(self)),
            style::caption(summary),
            None,
            expanded.then(|| content.into()),
        )
    }
}

fn status(enabled: bool) -> &'static str {
    if enabled { "已启用" } else { "已禁用" }
}

fn list<'a>(
    shell: &Shell,
    form: &EditFormState,
    selected: Option<usize>,
    operator: impl Fn(&StageId) -> &'a str,
    locked: bool,
) -> Element<'a, Message> {
    let mut list = column![].spacing(6);
    if Section::List.expanded(shell) {
        for (i, s) in form.stages.iter().enumerate() {
            let current = Some(i) == selected;
            list = list.push(
                button(column![
                    style::body(format!("{}. {}", i + 1, s.display_name)),
                    style::caption(format!("{} · {}", operator(&s.stage_id), status(s.enabled)))
                ])
                .width(Length::Fill)
                .style(style::row_style(current))
                .on_press_maybe((!locked).then(|| Message::SelectStage(s.stage_id.clone()))),
            );
            if current {
                list = list.push(
                    row![
                        icon_button(
                            Icon::Up,
                            "上移阶段",
                            (!locked && i > 0).then_some(Message::MoveStageUp(i))
                        ),
                        icon_button(
                            Icon::Down,
                            "下移阶段",
                            (!locked && i + 1 < form.stages.len())
                                .then_some(Message::MoveStageDown(i))
                        ),
                        style::compact_action(
                            if s.enabled { "禁用" } else { "启用" },
                            (!locked).then_some(Message::ToggleStage(i))
                        ),
                        style::danger_action("移除", (!locked).then_some(Message::RemoveStage(i)))
                    ]
                    .spacing(4)
                    .wrap(),
                );
            }
        }
        if selected.is_some() {
            list = list.push(new_button(locked));
        }
    }
    let count = form.stages.len();
    let summary = selected.map_or_else(
        || format!("共 {count} 项"),
        |i| format!("第 {} / {count} 项", i + 1),
    );
    Section::List.view(shell, "阶段列表", summary, style::inset(list))
}

fn new_button(locked: bool) -> Element<'static, Message> {
    style::action(
        "新建阶段",
        (!locked).then_some(Message::Workspace(Action::NewStage)),
    )
    .into()
}
pub(super) fn view<'a>(
    shell: &'a Shell,
    form: &'a EditFormState,
    selected: Option<usize>,
    catalog: Option<&'a OperatorEditorCatalog>,
    locked: bool,
    screen: &'a EditScreenSnapshot,
) -> Element<'a, Message> {
    let Some(channel) = screen
        .draft
        .channels
        .iter()
        .find(|c| Some(&c.channel_id) == shell.edit_channel.as_ref())
    else {
        return style::muted("请先选择或添加通道").into();
    };
    let new = shell.workspace.new_stage || shell.new_stage_editor.is_some();
    let selected = selected.filter(|_| !new);
    let operator = |id: &StageId| {
        channel
            .stages
            .iter()
            .find(|s| &s.stage_id == id)
            .map(|s| {
                catalog
                    .and_then(|c| c.entry(&s.operator_id))
                    .map_or(s.operator_id.as_str(), |e| &e.display_name)
            })
            .unwrap_or("阶段已不存在")
    };
    let count = form.stages.len();
    let mut body = column![].spacing(10);
    if count > 0 {
        body = body.push(list(shell, form, selected, operator, locked));
    }
    let mut footer = column![].spacing(4);
    let mut actions = row![].spacing(6);
    let mut title = channel.display_name.clone();
    let mut kind = None;
    let mut color = None;
    let mut dirty = false;
    let units = workspace::dirty(shell);
    if new {
        title = format!("新建阶段 · {title}");
        kind = shell.new_stage_editor;
        dirty = units.contains(&workspace::Unit::NewStage);
        if let Some(catalog) = catalog {
            let choices = operator_editor::choices(catalog);
            let choice = choices
                .iter()
                .find(|c| Some(&c.operator_id) == shell.selected_new_operator.as_ref())
                .cloned();
            let supported = choice
                .as_ref()
                .is_some_and(|c| operator_editor::supports_new_stage(catalog, &c.operator_id));
            body = body.push(
                iced::widget::pick_list(choices, choice, |c| {
                    Message::SelectNewOperator(c.operator_id)
                })
                .placeholder("请选择算子")
                .width(Length::Fill),
            );
            if kind.is_none() {
                if !supported && shell.selected_new_operator.is_some() {
                    body = body.push(style::warning("该算子暂无专用参数编辑器，不能新增。"));
                }
                actions = actions.push(style::primary_action(
                    "填写参数",
                    (!locked && supported).then_some(Message::AddSelectedOperator),
                ));
            }
        }
        if let Some(kind) = kind {
            let (name, edit) = match kind {
                Kind::ColorMeanMatch => {
                    color = Some(&shell.insert_form);
                    (
                        &shell.insert_display_name,
                        Message::EditInsertDisplayName as fn(String) -> Message,
                    )
                }
                Kind::ShapeTemplateMatch => (
                    &shell.shape_display_name,
                    Message::EditShapeDisplayName as fn(String) -> Message,
                ),
            };
            body = body.push(Section::Basic.view(
                shell,
                "基本属性",
                "",
                operator_editor::labeled_input("阶段名称", name, edit, locked),
            ));
        }
    } else if let Some(i) = selected {
        let s = &form.stages[i];
        title = format!("{title} › {} · {}", s.display_name, status(s.enabled));
        let name_dirty = units.contains(&workspace::Unit::StageName(s.stage_id.clone()));
        dirty = units.contains(&workspace::Unit::Parameters(s.stage_id.clone()));
        let basic = column![
            style::caption(format!("阶段 ID：{}", s.stage_id.as_str())),
            row![
                text_input("阶段名称", &s.display_name)
                    .on_input_maybe((!locked).then_some(Message::EditStageDisplayName)),
                style::action(
                    "提交名称",
                    (!locked && name_dirty).then_some(Message::SubmitStageDisplayName)
                )
            ]
            .spacing(4)
        ]
        .spacing(4);
        let summary = row![style::caption(operator(&s.stage_id))]
            .push(name_dirty.then(|| badge("名称未提交", Badge::Pending)))
            .spacing(4)
            .wrap();
        body = body.push(style::controls::section(
            "基本属性",
            Message::Workspace(Action::ToggleSection(Section::Basic)),
            summary,
            None,
            Section::Basic.expanded(shell).then(|| basic.into()),
        ));
        if let Some(error) = &shell.edit_error
            && let ErrorTarget::Stage {
                channel_index,
                index,
                ..
            } = error.target
            && index == i as u64
            && screen
                .draft
                .channels
                .get(channel_index as usize)
                .is_some_and(|c| c.channel_id == channel.channel_id)
        {
            body = body.push(style::error(&error.message));
        }
        if let Some(f) = &s.parameters {
            kind = Some(Kind::ColorMeanMatch);
            color = Some(f);
        } else if shape_authoring_view::placement_for_selected(shell, screen).is_some() {
            kind = Some(Kind::ShapeTemplateMatch);
        } else {
            body = body.push(style::muted(
                "该算子暂无可用的专用参数编辑器，仍可修改阶段名称。",
            ));
        }
    } else {
        body = body.push(style::muted(if count == 0 {
            "当前通道没有阶段"
        } else {
            "请展开列表选择阶段"
        }));
        actions = actions.push(new_button(locked));
    }
    let header = row![style::section_title(title)]
        .push(dirty.then(|| badge("未提交", Badge::Pending)))
        .spacing(4)
        .align_y(iced::Center)
        .wrap();
    if let Some(note) = &shell.workspace.extraction_note {
        footer = footer.push(style::warning(note));
    } else if shell.workspace.candidate_expired {
        footer = footer.push(style::warning(
            "草稿版本或提取来源已变化，候选已失效，请重新提取。",
        ));
    }
    if shell.workspace.candidate_expired || shell.workspace.extraction_note.is_some() {
        let retry = match kind {
            Some(Kind::ColorMeanMatch) => color_extraction_view::extract(shell, screen, selected),
            Some(Kind::ShapeTemplateMatch) => shape_authoring_view::extract(shell, new),
            None => None,
        };
        actions = actions.push(style::action("重新提取", retry));
    }
    if let Some(f) = color {
        body = body.push(color_extraction_view::view(shell, screen, selected, f));
        if let Some(candidate) = color_extraction_view::actions(shell, new) {
            footer = footer.push(candidate);
        } else {
            actions = actions.push(style::primary_action(
                if new { "新增阶段" } else { "更新参数" },
                (!locked && f.tolerance_percent_input.error.is_none())
                    .then(|| selected.map_or(Message::InsertStage, Message::SubmitStageParameters)),
            ));
        }
    } else if kind == Some(Kind::ShapeTemplateMatch) {
        body = body.push(shape_authoring_view::view(shell, new));
        if let Some(candidate) = shape_authoring_view::actions(shell, new) {
            footer = footer.push(candidate);
        } else if !new {
            actions = actions.push(style::primary_action(
                "更新参数",
                (!locked && shell.shape_form.tolerance_percent_input.error.is_none())
                    .then_some(Message::SubmitShapeParameters),
            ));
        }
    }
    if new {
        actions = actions.push(style::action(
            "取消新增",
            (!locked).then_some(Message::CancelNewStage),
        ));
    }
    style::controls::fixed_panel(header, body, footer.push(actions.wrap()))
}
