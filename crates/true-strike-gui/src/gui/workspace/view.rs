use super::*;
use iced::{
    Fill,
    widget::{column, opaque, pick_list, row, scrollable, stack},
};
use layout::Panel;
use navigation::{Phase, Target};
use style::controls::{BAR_HEIGHT, Badge, Icon, badge, icon_button, review_button};

#[derive(Clone, PartialEq)]
struct Choice<T>(String, Option<T>);
impl<T> fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
fn action(a: Action) -> Option<Message> {
    Some(Message::Workspace(a))
}
fn bar<'a>(body: iced::widget::Row<'a, Message>) -> Element<'a, Message> {
    scrollable(body.spacing(8).align_y(iced::Center))
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(6).scroller_width(6),
        ))
        .width(Fill)
        .height(BAR_HEIGHT)
        .into()
}
fn list(shell: &Shell, units: &[Unit]) -> String {
    units
        .iter()
        .map(|u| u.label(shell))
        .collect::<Vec<_>>()
        .join("；")
}

pub(in crate::gui) fn view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> Element<'a, Message> {
    if shell.devices.pairing.is_some()
        && !shell
            .workspace
            .pending
            .as_ref()
            .is_some_and(|p| p.phase == Phase::Processing)
    {
        return confirm(shell, screen, pairing::view(shell));
    }
    let locked = operator_editor::editor_locked(shell);
    let state = &shell.workspace;
    let units = dirty(shell);
    let runtime = shell.started.as_ref().unwrap();
    let status = &runtime.snapshot.camera_status;
    let mut channels: Vec<_> = screen
        .draft
        .channels
        .iter()
        .map(|c| {
            Choice(
                format!(
                    "{} · {} · {}",
                    c.display_name,
                    c.channel_id.as_str(),
                    status
                        .get(&c.channel_id)
                        .map_or("未配对", |s| texts::camera_status_text(Some(s.actor)))
                ),
                Some(c.channel_id.clone()),
            )
        })
        .collect();
    channels.push(Choice("＋ 新建通道".to_owned(), None));
    let channel = channels
        .iter()
        .find(|c| c.1 == shell.edit_channel && (c.1.is_some() || state.new_channel))
        .cloned();
    let mut stages: Vec<_> = edit::stages(&screen.draft, shell.edit_channel.as_ref())
        .iter()
        .enumerate()
        .map(|(i, s)| {
            Choice(
                format!(
                    "{}. {} · {}",
                    i + 1,
                    s.display_name,
                    if s.enabled { "启用" } else { "禁用" }
                ),
                Some(s.stage_id.clone()),
            )
        })
        .collect();
    if shell.edit_channel.is_some() {
        stages.push(Choice("＋ 新建阶段".to_owned(), None));
    }
    let stage = stages
        .iter()
        .find(|c| {
            if shell.new_stage_editor.is_some() || state.new_stage {
                c.1.is_none()
            } else {
                c.1.is_some() && c.1.as_ref() == shell.stage_selection.selected()
            }
        })
        .cloned();
    let path = row![
        pick_list(channels, channel, |choice| choice
            .1
            .map_or(Message::Workspace(Action::NewChannel), |id| {
                Message::Channel(channels::Action::Select(id))
            }))
        .placeholder("选择通道")
        .width(180),
        text("›"),
        pick_list(stages, stage, |choice| choice.1.map_or(
            Message::Workspace(Action::NewStage),
            Message::SelectStage
        ))
        .placeholder("选择阶段")
        .width(160)
    ]
    .align_y(iced::Center)
    .spacing(4);
    let invalid_reference = match shell.edit_form.as_ref().map(|form| &form.decision_rule) {
        Some(DecisionRuleForm::Expression(root)) => reference_candidates::has_invalid_reference(
            &screen.draft,
            &runtime._editor_catalog,
            root,
        ),
        _ => false,
    };
    let dispatcher = state
        .layout
        .dispatcher(|p| {
            (p == Panel::Feedback && result_views::attention(shell, screen))
                || (p == Panel::Decision && invalid_reference)
                || (p == Panel::Stages
                    && (state.candidate_expired || state.extraction_note.is_some()))
                || units.iter().any(|u| match p {
                    Panel::Channels => matches!(u, Channel(_) | NewChannel),
                    Panel::Stages => u.stage(),
                    Panel::Decision => *u == Decision,
                    Panel::Feedback | Panel::Observation => false,
                })
        })
        .map(Message::Layout);
    let divider = || iced::widget::container(iced::widget::rule::vertical(1)).height(24);
    let (review, tone) = if !state.conflicts.is_empty() {
        ("输入冲突", Badge::Pending)
    } else if units.is_empty() {
        ("无未提交输入", Badge::Neutral)
    } else {
        ("有未提交输入", Badge::Pending)
    };
    let mut global = row![
        style::section_title(screen.draft.name.clone()),
        if shell.unsaved_changes {
            badge("草稿未保存", Badge::Pending)
        } else {
            iced::widget::container(style::success("草稿已保存"))
        },
        style::action("详情 / 改名", action(Action::Details(!state.details))),
        review_button(
            review,
            tone,
            Message::Workspace(Action::Review(!state.review))
        ),
        divider(),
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
        divider(),
        style::primary_action("保存", (!locked).then_some(Message::SaveDraft)),
        style::action("返回主页", (!locked).then_some(Message::ReturnHome)),
        style::action("退出", (!locked).then_some(Message::Exit))
    ];
    if let Some(pending) = &state.pending
        && pending.phase == Phase::Processing
    {
        let todo = pending.affected(shell);
        global = row![
            style::body(pending.target.label()),
            style::action("取消切换", action(Action::Cancel)),
            style::primary_action(
                "复核并继续",
                (!locked && todo.is_empty()).then_some(Message::Workspace(Action::Continue))
            ),
            style::muted(if todo.is_empty() {
                "已处理，请核对目标".into()
            } else {
                list(shell, &todo)
            }),
            divider(),
            global.spacing(8).align_y(iced::Center)
        ];
    }
    let layer = state.layout.operation(Message::Layout, move |panel| {
        edit_views::body(shell, screen, panel)
    });
    let mut layers = stack![layer];
    if state.details
        && let Some(form) = &shell.edit_form
    {
        layers = layers.push(opaque(
            style::panel(
                "方案详情",
                column![
                    style::body(format!(
                        "ID：{} · 修订 {}",
                        screen.draft.scheme_id.as_str(),
                        screen.draft.revision
                    )),
                    style::muted(screen.config_path.display().to_string()),
                    text_input("方案名", &form.name)
                        .on_input_maybe((!locked).then_some(Message::EditName)),
                    row![
                        style::primary_action("提交名称", (!locked).then_some(Message::SubmitName)),
                        icon_button(Icon::Close, "关闭详情", action(Action::Details(false)))
                    ]
                    .wrap()
                ]
                .spacing(8),
            )
            .max_width(460),
        ));
    }
    if state.review {
        let mut body = column![
            style::muted("校验、测试与保存只使用已提交草稿"),
            style::body(list(shell, &units))
        ]
        .spacing(8);
        if let Some(error) = &shell.edit_error {
            body = body.push(style::error(error.message.clone()));
        }
        if !state.conflicts.is_empty() {
            body = body
                .push(style::error(format!(
                    "依据的字段或对象已变化，请核对：{}",
                    list(shell, &state.conflicts)
                )))
                .push(style::danger_action(
                    "放弃冲突输入并重新载入",
                    action(Action::ResetConflicts),
                ));
        }
        layers = layers.push(opaque(
            style::panel(
                "未提交输入",
                body.push(icon_button(
                    Icon::Close,
                    "关闭输入复核",
                    action(Action::Review(false)),
                )),
            )
            .max_width(460),
        ));
    }
    let base = column![
        bar(global),
        row![path, dispatcher].spacing(8).height(BAR_HEIGHT),
        layers.width(Fill).height(Fill)
    ]
    .width(Fill)
    .height(Fill);
    confirm(shell, screen, base.into())
}
fn confirm<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    base: Element<'a, Message>,
) -> Element<'a, Message> {
    let state = &shell.workspace;
    let status = &shell.started.as_ref().unwrap().snapshot.camera_status;
    let layers = stack![base];
    let Some(pending) = state
        .pending
        .as_ref()
        .filter(|p| p.phase != Phase::Processing)
    else {
        return layers.into();
    };
    let mut prompt = column![style::section_title(pending.target.label())].spacing(12);
    if pending.phase == Phase::Delete {
        let impact = if let Target::RemoveChannel(id) = &pending.target {
            let count = edit::stages(&screen.draft, Some(id)).len();
            format!(
                "将同时删除 {count} 个阶段，解除设备绑定（{}）。请核对整件判定引用。",
                status.get(id).map_or("未配对", |s| s.device_id.as_str())
            )
        } else {
            "将移除此阶段，请核对整件判定引用。".into()
        };
        prompt = prompt.push(style::body(impact)).push(style::danger_action(
            "确认删除",
            action(Action::ConfirmDelete),
        ));
    } else {
        prompt = prompt
            .push(style::body(format!(
                "以下输入或候选将被替换：{}",
                list(shell, &pending.affected(shell))
            )))
            .push(style::muted("先提交将留在原对象，逐项处理后再复核并继续。"))
            .push(
                row![
                    style::primary_action("先提交", action(Action::Process)),
                    style::danger_action("放弃这些修改", action(Action::Discard))
                ]
                .spacing(8)
                .wrap(),
            );
    }
    let modal = container(
        style::plain_panel(prompt.push(style::action("取消切换", action(Action::Cancel))))
            .max_width(520),
    )
    .center(Fill)
    .style(|_| container::background(iced::Color::from_rgba(0., 0., 0., 0.32)));
    layers.push(layout::shield(modal, Fill)).into()
}
