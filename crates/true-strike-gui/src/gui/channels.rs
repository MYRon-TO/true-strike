//! Editing targets and uncommitted device choices belong to the current edit session only.
use super::*;
use iced::widget::{column, row};
use style::controls::{Icon, icon_button};

#[derive(Default)]
pub(super) struct ChannelForm {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) rename: String,
    pub(super) pending_insert: Option<ChannelId>,
}

#[derive(Clone)]
pub(super) enum Action {
    Select(ChannelId),
    Id(String),
    Name(String),
    Rename(String),
    Insert,
    SubmitName,
}

pub(super) fn view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    locked: bool,
) -> Element<'a, Message> {
    let form = &shell.channel_form;
    let action = |a| (!locked).then_some(Message::Channel(a));
    let status = &shell
        .started
        .as_ref()
        .expect("edit screen")
        .snapshot
        .camera_status;
    let mut list = column![
        style::section_title(format!("通道 · {} 路", screen.draft.channels.len())),
        style::action(
            "新建通道",
            (!locked).then_some(Message::Workspace(workspace::Action::NewChannel))
        ),
    ]
    .spacing(6);
    for (i, c) in screen.draft.channels.iter().enumerate() {
        let id = &c.channel_id;
        let selected = shell.edit_channel.as_ref() == Some(id);
        let label = format!(
            "{}. {} ({}) · {} 个阶段 · {}",
            i + 1,
            c.display_name,
            id.as_str(),
            c.stages.len(),
            status
                .get(id)
                .map_or("未配对", |s| texts::camera_status_text(Some(s.actor)))
        );
        list = list.push(
            style::choice_action(label, action(Action::Select(id.clone())), selected)
                .width(Length::Fill),
        );
    }
    let current = screen
        .draft
        .channels
        .iter()
        .enumerate()
        .find(|(_, c)| Some(&c.channel_id) == shell.edit_channel.as_ref());
    if let Some((i, c)) = current {
        let id = &c.channel_id;

        let move_before = |index: usize| {
            Message::SubmitMutation(EditRequest::MoveChannel {
                channel_id: id.clone(),
                before_channel_id: screen
                    .draft
                    .channels
                    .get(index)
                    .map(|c| c.channel_id.clone()),
            })
        };
        list = list
            .push(style::section_title(format!("当前通道 · {}", id.as_str())))
            .push(style::muted(format!(
                "设备：{}",
                status.get(id).map_or("未配对", |s| s.device_id.as_str())
            )))
            .push(
                row![
                    text_input("通道展示名", &form.rename).on_input_maybe(
                        (!locked).then_some(|value| Message::Channel(Action::Rename(value)))
                    ),
                    style::compact_action("改名", action(Action::SubmitName))
                ]
                .spacing(4),
            )
            .push(
                row![
                    icon_button(
                        Icon::Up,
                        "上移通道",
                        (!locked && i > 0).then(|| move_before(i - 1))
                    ),
                    icon_button(
                        Icon::Down,
                        "下移通道",
                        (!locked && i + 1 < screen.draft.channels.len())
                            .then(|| move_before(i + 2))
                    ),
                ]
                .spacing(4)
                .wrap(),
            )
            .push(style::muted(format!(
                "删除会移除 {} 个阶段并解除设备绑定，请核对判定引用。",
                c.stages.len()
            )))
            .push(
                row![style::danger_action(
                    "删除通道",
                    (!locked)
                        .then(|| Message::SubmitMutation(EditRequest::RemoveChannel(id.clone())))
                )]
                .spacing(4)
                .wrap(),
            );
    }
    let list = list.push(style::action(
        "配对设备…",
        (!locked).then_some(Message::Pair(pairing::Action::BeginEdit)),
    ));
    let footer: Element<'a, Message> = if shell.workspace.new_channel
        || !form.id.is_empty()
        || !form.name.is_empty()
        || screen.draft.channels.is_empty()
    {
        column![
            style::muted("新建通道 · ID 必须唯一，展示名可修改"),
            text_input("新增通道 ID", &form.id)
                .on_input_maybe((!locked).then_some(|value| Message::Channel(Action::Id(value)))),
            row![
                text_input("新通道展示名", &form.name).on_input_maybe(
                    (!locked).then_some(|value| Message::Channel(Action::Name(value)))
                ),
                style::action("添加通道", action(Action::Insert))
            ]
            .spacing(4)
            .wrap()
        ]
        .spacing(4)
        .into()
    } else {
        style::muted("选择通道后管理名称、顺序和设备").into()
    };
    style::controls::fixed_panel(style::section_title("通道管理"), list, footer)
}

pub(super) fn reset_target(shell: &mut Shell) {
    shell.roi_selection.cancel();
    shell.shape_authoring.clear();
    shell.color_extraction = ColorExtractionState::Idle;
    shell.new_stage_editor = None;
    shell.selected_new_operator = None;
    shell.pending_insert_stage_id = None;
    shell.insert_form = ColorMeanMatchForm::default();
    shell.shape_form = ShapeTemplateMatchForm::default();
    shell.shape_form_provenance = None;
    shell.insert_display_name = "颜色阶段".into();
    shell.shape_display_name = "轮廓阶段".into();
    shell.workspace.new_stage = false;
    shell.workspace.candidate_expired = false;
    shell.workspace.extraction_note = None;
    shell.workspace.close_candidate();
}

pub(super) fn select(shell: &mut Shell, id: ChannelId) {
    let Some(screen) = shell
        .started
        .as_ref()
        .and_then(|runtime| color_extraction::edit_screen(&runtime.snapshot.screen))
    else {
        return;
    };
    let Some(channel) = screen.draft.channels.iter().find(|c| c.channel_id == id) else {
        return;
    };
    if shell.edit_channel.as_ref() == Some(&id) {
        return;
    }
    shell.channel_form.rename = channel.display_name.clone();
    shell.workspace.live.get_or_insert_with(|| id.clone());
    shell.workspace.new_channel = false;
    shell.edit_channel = Some(id);
    let mut form = EditFormState::from_snapshot(&screen.draft, shell.edit_channel.as_ref());
    if let Some(previous) = shell
        .edit_form
        .take()
        .filter(|old| old.source_version == form.source_version)
    {
        form.name = previous.name;
        form.decision_rule = previous.decision_rule;
    }
    shell.edit_form = Some(form);
    reset_target(shell);
    let runtime = shell.started.as_ref().unwrap();
    shell
        .stage_selection
        .reconcile(&runtime.snapshot.screen, shell.edit_channel.as_ref());
    refresh::sync_selected_shape(shell);
}

pub(super) fn reconcile(shell: &mut Shell, screen: &EditScreenSnapshot) {
    if shell.edit_session_id != Some(screen.mode_session_id) {
        shell.workspace = Default::default();
        reset_target(shell);
        shell.selected_expression_path.clear();
        if shell.modify_observation.take().is_some() || shell.edit_session_id.is_some() {
            shell.command_in_flight = false;
        }
        shell.channel_form = ChannelForm::default();
        shell.edit_channel = None;
        // The edit snapshot can arrive before EnteredEdit. Keep the reliable reply's
        // generation alive, but never expose Home's pending bindings in Edit.
        if shell.home_request.is_some() {
            shell.devices.available.clear();
            shell.devices.selected.clear();
        } else {
            shell.devices.reset();
        }
        shell.edit_form = None;
        shell.stage_selection.clear();
    }
    shell.devices.reconcile_channels(screen);
}

pub(super) fn modify_failed(shell: &mut Shell) {
    shell.channel_form.pending_insert = None;
}

pub(super) fn update(shell: &mut Shell, action: Action) -> Task<Message> {
    if !matches!(
        shell.started.as_ref().map(|r| &r.snapshot.screen),
        Some(Screen::Edit(_))
    ) || operator_editor::editor_locked(shell)
    {
        return Task::none();
    }
    match action {
        Action::Select(id) => select(shell, id),
        Action::Id(value) => shell.channel_form.id = value,
        Action::Name(value) => shell.channel_form.name = value,
        Action::Rename(value) => shell.channel_form.rename = value,
        Action::Insert => {
            let Ok(id) = ChannelId::new(&shell.channel_form.id) else {
                shell.notice = Some(
                    "通道 ID 需以小写字母开头，仅限小写字母、数字和下划线，最多 64 字符".into(),
                );
                return Task::none();
            };
            shell.channel_form.pending_insert = Some(id.clone());
            return super::update::update(
                shell,
                Message::SubmitMutation(EditRequest::InsertChannel {
                    channel_id: id,
                    display_name: shell.channel_form.name.clone(),
                    before_channel_id: None,
                }),
            );
        }
        Action::SubmitName => {
            if let Some(id) = shell.edit_channel.clone() {
                return super::update::update(
                    shell,
                    Message::SubmitMutation(EditRequest::SetChannelDisplayName {
                        channel_id: id,
                        display_name: shell.channel_form.rename.clone(),
                    }),
                );
            }
        }
    }
    Task::none()
}
