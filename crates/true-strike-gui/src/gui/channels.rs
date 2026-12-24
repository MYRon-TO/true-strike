//! Editing targets and uncommitted device choices belong to the current edit session only.
use super::*;
use crate::app_controller::message::OpenEditChannelsResponse;
use iced::widget::{column, row};

#[derive(Default)]
pub(super) struct ChannelForm {
    id: String,
    name: String,
    rename: String,
    pending_insert: Option<ChannelId>,
    pending_devices: Option<(u64, crate::domain::id::ModeSessionId, u64)>,
}

#[derive(Clone)]
pub(super) enum Action {
    Select(ChannelId),
    Id(String),
    Name(String),
    Rename(String),
    Insert,
    SubmitName,
    Enumerate,
    Enumerated(u64, EnumerateCameraDevicesResponse),
    OpenCurrent,
    OpenRemaining,
    Opened(u64, OpenEditChannelsResponse),
}

pub(super) fn can_select_device(shell: &Shell, id: &ChannelId) -> bool {
    let Some(runtime) = &shell.started else {
        return false;
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return false;
    };
    needs_device(&runtime.snapshot.camera_status, id)
        && screen
            .draft
            .channels
            .iter()
            .any(|channel| &channel.channel_id == id)
}

fn needs_device(status: &CameraStatus, id: &ChannelId) -> bool {
    !matches!(
        status.get(id).map(|s| s.actor),
        Some(CameraActorProjection::Capturing)
    )
}

fn bindings(
    shell: &Shell,
    screen: &EditScreenSnapshot,
    status: &CameraStatus,
    all: bool,
) -> Option<Vec<CameraBinding>> {
    let channels = screen.draft.channels.iter().filter(|c| {
        (all || Some(&c.channel_id) == shell.edit_channel.as_ref())
            && needs_device(status, &c.channel_id)
    });
    let bindings = channels
        .map(|c| {
            Some(CameraBinding {
                channel_id: c.channel_id.clone(),
                device_id: shell.devices.selected.get(&c.channel_id)?.clone(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    (!bindings.is_empty()).then_some(bindings)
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
        style::section_title("通道与设备"),
        style::action("枚举 / 刷新摄像头", action(Action::Enumerate))
    ]
    .spacing(6);
    for (i, c) in screen.draft.channels.iter().enumerate() {
        let id = &c.channel_id;
        let selected = shell.edit_channel.as_ref() == Some(id);
        let label = format!(
            "{}. {} ({}) · {}",
            i + 1,
            c.display_name,
            id.as_str(),
            texts::camera_status_text(status.get(id).map(|s| s.actor))
        );
        list = list.push(
            style::choice_action(label, action(Action::Select(id.clone())), selected)
                .width(Length::Fill),
        );
        if needs_device(status, id) {
            list = list.push(views::device_picker(&shell.devices, id));
        }
        if selected {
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
                        style::compact_action(
                            "上移",
                            (!locked && i > 0).then(|| move_before(i - 1))
                        ),
                        style::compact_action(
                            "下移",
                            (!locked && i + 1 < screen.draft.channels.len())
                                .then(|| move_before(i + 2))
                        ),
                        style::danger_action(
                            "删除通道",
                            (!locked).then(|| Message::SubmitMutation(EditRequest::RemoveChannel(
                                id.clone()
                            )))
                        )
                    ]
                    .spacing(4)
                    .wrap(),
                );
        }
    }
    let open = |all| {
        (!locked && bindings(shell, screen, status, all).is_some()).then_some(Message::Channel(
            if all {
                Action::OpenRemaining
            } else {
                Action::OpenCurrent
            },
        ))
    };
    list.push(
        row![
            style::action("打开当前路", open(false)),
            style::action("打开剩余全部", open(true))
        ]
        .spacing(4)
        .wrap(),
    )
    .push(style::muted("按路选择设备。观察预览，工件就位后手动测试。"))
    .push(
        text_input("新增通道 ID", &form.id)
            .on_input_maybe((!locked).then_some(|value| Message::Channel(Action::Id(value)))),
    )
    .push(
        row![
            text_input("新通道展示名", &form.name)
                .on_input_maybe((!locked).then_some(|value| Message::Channel(Action::Name(value)))),
            style::action("添加通道", action(Action::Insert))
        ]
        .spacing(4),
    )
    .into()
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
    shell.edit_error = None;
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
    if shell
        .edit_form
        .as_ref()
        .is_some_and(|f| f.source_version == screen.draft.draft_version)
    {
        return;
    }
    let channels = &screen.draft.channels;
    if let Some(id) = shell
        .channel_form
        .pending_insert
        .take()
        .filter(|id| channels.iter().any(|c| &c.channel_id == id))
    {
        shell.edit_channel = Some(id);
        shell.channel_form.id.clear();
        shell.channel_form.name.clear();
    }
    if let Some(c) = channels
        .iter()
        .find(|c| Some(&c.channel_id) == shell.edit_channel.as_ref())
    {
        shell.channel_form.rename = c.display_name.clone();
    } else {
        shell.edit_channel = None;
        shell.channel_form.rename.clear();
    }
    shell
        .devices
        .selected
        .retain(|id, _| channels.iter().any(|c| &c.channel_id == id));
    if shell.modify_observation.is_none() {
        reset_target(shell);
    }
}

pub(super) fn modify_failed(shell: &mut Shell) {
    shell.channel_form.pending_insert = None;
}

pub(super) fn update(shell: &mut Shell, action: Action) -> Task<Message> {
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Task::none();
    };
    let context = (screen.mode_session_id, screen.draft.draft_version);
    if let Action::Enumerated(generation, _) | Action::Opened(generation, _) = &action {
        let Some((pending, session, version)) = shell.channel_form.pending_devices else {
            return Task::none();
        };
        if *generation != pending {
            return Task::none();
        }
        shell.channel_form.pending_devices = None;
        shell.command_in_flight = false;
        if (session, version) != context || pending != shell.devices.generation {
            return Task::none();
        }
    } else if operator_editor::editor_locked(shell) {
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
        Action::Enumerate | Action::OpenCurrent | Action::OpenRemaining => {
            let client = runtime.client.clone();
            let batch = if matches!(action, Action::Enumerate) {
                shell.devices.reset();
                None
            } else {
                let Some(batch) = bindings(
                    shell,
                    screen,
                    &runtime.snapshot.camera_status,
                    matches!(action, Action::OpenRemaining),
                ) else {
                    return Task::none();
                };
                shell.devices.generation += 1;
                Some(batch)
            };
            let generation = shell.devices.generation;
            shell.channel_form.pending_devices = Some((generation, context.0, context.1));
            shell.command_in_flight = true;
            return Task::perform(
                async move {
                    match batch {
                        None => {
                            Action::Enumerated(generation, client.enumerate_camera_devices().await)
                        }
                        Some(batch) => {
                            Action::Opened(generation, client.open_edit_channels(batch).await)
                        }
                    }
                },
                Message::Channel,
            );
        }
        Action::Enumerated(_, result) => {
            shell.notice = match result {
                EnumerateCameraDevicesResponse::Devices(devices) => {
                    shell.devices.available = devices;
                    shell
                        .devices
                        .available
                        .is_empty()
                        .then(|| "未发现摄像头".into())
                }
                EnumerateCameraDevicesResponse::EnumerationFailed(_) => {
                    Some("枚举摄像头失败，请重试".into())
                }
                EnumerateCameraDevicesResponse::ShuttingDown => Some("系统正在关闭".into()),
                EnumerateCameraDevicesResponse::InvalidMode(_) => {
                    Some("当前模式不能枚举摄像头".into())
                }
            }
        }
        Action::Opened(_, result) => {
            shell.notice = Some(match result {
                OpenEditChannelsResponse::ChannelsOpened(ids) => {
                    for id in &ids {
                        shell.devices.selected.remove(id);
                    }
                    format!("已打开 {} 路摄像头", ids.len())
                }
                OpenEditChannelsResponse::BindingInvalid(error) => {
                    texts::binding_error_text(&error)
                }
                OpenEditChannelsResponse::CameraUnavailable(error) => {
                    texts::camera_unavailable_text(&error)
                }
                OpenEditChannelsResponse::ShuttingDown => "系统正在关闭".into(),
                OpenEditChannelsResponse::PairingInvalid(_) => "请先结束当前设备配对".into(),
                OpenEditChannelsResponse::InvalidMode(_) => "当前模式不能打开摄像头".into(),
            });
            return refresh::latest_values(shell);
        }
    }
    Task::none()
}
