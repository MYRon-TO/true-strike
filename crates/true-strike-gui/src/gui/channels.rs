//! Editing targets and uncommitted device choices belong to the current edit session only.
use super::*;
use crate::app_controller::message::ApplyEditBindingsResponse;
use iced::widget::{column, row};
use style::controls::{Icon, icon_button};

#[derive(Default)]
pub(super) struct ChannelForm {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) rename: String,
    pub(super) pending_insert: Option<ChannelId>,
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
    Enumerated(u64, BeginPairingResponse),
    OpenCurrent,
    OpenRemaining,
    Opened(u64, PairingId, ApplyEditBindingsResponse),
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

pub(super) struct EditBindings {
    pairing_id: PairingId,
    pub(super) assignments: Vec<ChannelAssignment>,
    pub(super) retained: Vec<(ChannelId, crate::domain::id::CaptureId)>,
}

pub(super) fn bindings(
    shell: &Shell,
    screen: &EditScreenSnapshot,
    status: &CameraStatus,
    all: bool,
) -> Option<EditBindings> {
    let pairing_id = shell.devices.pairing?;
    let mut retained = Vec::new();
    let mut requested = false;
    let mut assignments = Vec::new();
    for c in &screen.draft.channels {
        let id = &c.channel_id;
        let device_id = if !needs_device(status, id) {
            let active = status.get(id)?;
            retained.push((id.clone(), active.capture_id));
            Some(active.device_id.clone())
        } else if all || Some(id) == shell.edit_channel.as_ref() {
            requested = true;
            Some(shell.devices.selected.get(id)?.clone())
        } else {
            None
        };
        assignments.push(ChannelAssignment {
            channel_id: id.clone(),
            device_id,
        });
    }
    requested.then_some(EditBindings {
        pairing_id,
        assignments,
        retained,
    })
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
    list = list
        .push(style::controls::separator())
        .push(
            row![
                style::section_title("设备配对"),
                style::action("搜索 / 刷新摄像头", action(Action::Enumerate))
            ]
            .align_y(iced::Center)
            .spacing(6)
            .wrap(),
        )
        .push(style::caption(
            "刷新会清空待连接的选择，已连接通道保持不变。",
        ));
    let mut pending = 0;
    let mut missing = 0;
    for c in &screen.draft.channels {
        let id = &c.channel_id;
        if needs_device(status, id) {
            pending += 1;
            let note = if shell.devices.selected.contains_key(id) {
                "已选设备"
            } else {
                missing += 1;
                "待选设备"
            };
            list = list
                .push(style::body(format!(
                    "{}（{}）· {note}",
                    c.display_name,
                    id.as_str()
                )))
                .push(views::device_picker(&shell.devices, id));
        }
    }
    if pending > 0 && shell.devices.available.is_empty() {
        list = list.push(style::muted("暂无可选设备，请搜索或刷新摄像头。"));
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
    let current_label = current.map_or_else(
        || "尚未选择通道".to_owned(),
        |(_, c)| {
            let id = &c.channel_id;
            let note = if !needs_device(status, id) {
                "已连接，无需重复连接"
            } else if shell.devices.selected.contains_key(id) {
                "已选设备"
            } else {
                "请先选择设备"
            };
            format!("{}（{}）· {note}", c.display_name, id.as_str())
        },
    );
    let batch = if pending == 0 {
        "没有待连接通道".to_owned()
    } else {
        format!("待连接 {pending} 路，尚有 {missing} 路未选设备。全部选好后可批量连接。")
    };
    let list = list
        .push(style::body(format!("当前通道：{current_label}")))
        .push(style::action("仅连接当前通道", open(false)))
        .push(style::body(batch))
        .push(style::action("连接所有待连接通道", open(true)))
        .push(style::muted(
            "已有连接将保留。观察预览，工件就位后手动测试。",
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
    let channels = &screen.draft.channels;
    shell
        .devices
        .selected
        .retain(|id, _| channels.iter().any(|c| &c.channel_id == id));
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
    if let Action::Enumerated(generation, _) | Action::Opened(generation, ..) = &action {
        let Some((pending, session, version)) = shell.channel_form.pending_devices else {
            return Task::none();
        };
        if *generation != pending {
            return Task::none();
        }
        shell.channel_form.pending_devices = None;
        shell.command_in_flight = false;
        if (session, version) != context || pending != shell.devices.generation {
            if let Action::Opened(_, id, ApplyEditBindingsResponse::EditBindingsApplied(_)) =
                &action
                && shell.devices.pairing == Some(*id)
            {
                shell.devices.reset();
            }
            if session == context.0
                && let Action::Enumerated(
                    _,
                    BeginPairingResponse::PairingStarted { pairing_id, .. },
                ) = action
            {
                // Discard stale choices, but keep the handle for cancellation on refresh.
                shell.devices.pairing = Some(pairing_id);
            }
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
            let pairing = shell.devices.pairing;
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
                            if let Some(id) = pairing {
                                match client.cancel_pairing(id).await {
                                    CancelPairingResponse::PairingCancelled => (),
                                    CancelPairingResponse::ShuttingDown => {
                                        return Action::Enumerated(
                                            generation,
                                            BeginPairingResponse::ShuttingDown,
                                        );
                                    }
                                    CancelPairingResponse::InvalidMode(mode) => {
                                        return Action::Enumerated(
                                            generation,
                                            BeginPairingResponse::InvalidMode(mode),
                                        );
                                    }
                                    CancelPairingResponse::PairingInvalid(_) => (),
                                }
                            }
                            Action::Enumerated(
                                generation,
                                client.begin_pairing(PairingSource::Edit(context.0)).await,
                            )
                        }
                        Some(batch) => Action::Opened(
                            generation,
                            batch.pairing_id,
                            client
                                .apply_edit_bindings_with_retained(
                                    batch.pairing_id,
                                    context.1,
                                    batch.assignments,
                                    batch.retained,
                                )
                                .await,
                        ),
                    }
                },
                Message::Channel,
            );
        }
        Action::Enumerated(_, result) => {
            shell.notice = match result {
                BeginPairingResponse::PairingStarted {
                    pairing_id,
                    devices,
                } => {
                    shell.devices.pairing = Some(pairing_id);
                    shell.devices.available = devices;
                    shell
                        .devices
                        .available
                        .is_empty()
                        .then(|| "未发现摄像头".into())
                }
                BeginPairingResponse::EnumerationFailed(_) => Some("枚举摄像头失败，请重试".into()),
                BeginPairingResponse::ShuttingDown => Some("系统正在关闭".into()),
                BeginPairingResponse::InvalidMode(_) | BeginPairingResponse::PairingInvalid(_) => {
                    Some("当前模式不能枚举摄像头".into())
                }
            }
        }
        Action::Opened(_, _, result) => {
            use ApplyEditBindingsResponse as Response;
            shell.notice = Some(match result {
                Response::EditBindingsApplied(bindings) => {
                    shell.devices.reset();
                    format!("已打开 {} 路摄像头", bindings.len())
                }
                Response::DraftVersionConflict { .. } => "草稿已变化，请重新确认".into(),
                Response::BindingInvalid(error) => texts::binding_error_text(&error),
                Response::CameraUnavailable(error) => texts::camera_unavailable_text(&error),
                Response::ShuttingDown => "系统正在关闭".into(),
                Response::PairingInvalid(_) => {
                    shell.devices.reset();
                    "请重新枚举摄像头".into()
                }
                Response::InvalidMode(_) => "当前模式不能打开摄像头".into(),
            });
            return refresh::latest_values(shell);
        }
    }
    Task::none()
}
