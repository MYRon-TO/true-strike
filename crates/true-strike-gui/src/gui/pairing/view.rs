use super::*;
use iced::{
    Fill,
    widget::{Responsive, column, row, rule, scrollable, stack, tooltip},
};

use style::controls::{Badge, Icon, badge, icon_button};

fn assignment_tools(
    devices: &DeviceChoices,
    end: End,
    ready: bool,
) -> iced::widget::Row<'static, Message> {
    let (label, action) = devices.assignment_action(&end);
    let message = ready.then_some(Message::Pair(action.clone()));
    let mut tools = row![].spacing(4).align_y(iced::Center);
    if matches!(action, Action::Clear(_)) {
        tools = tools.push(style::action(label, message).style(|_, status| {
            use iced::widget::button::Status;
            let (bg, fg) = match status {
                Status::Disabled => (style::PAGE, style::TEXT_SECONDARY),
                Status::Active => (style::WARNING_SURFACE, style::WARNING),
                Status::Hovered | Status::Pressed => (style::WARNING, style::SURFACE),
            };
            iced::widget::button::Style {
                background: Some(bg.into()),
                text_color: fg,
                ..Default::default()
            }
        }));
        if devices.opposite_selection(&end).is_none() {
            tools = tools.push(style::compact_action(
                "换配",
                ready.then_some(Message::Pair(Action::Choose(end))),
            ));
        }
    } else {
        tools = tools.push(style::primary_action(label, message));
    }
    tools
}

fn assignment_status(
    peer: Option<&str>,
    selected: bool,
    invalid: bool,
) -> iced::widget::Row<'static, Message> {
    let state = match peer {
        Some(peer) if invalid => style::warning(format!("分配失效 · {peer}")),
        Some(peer) => style::body(format!("已分配 · {peer}")).color(style::PRIMARY),
        None => style::body("未分配").color(style::TEXT_SECONDARY),
    };
    row![]
        .push(selected.then(|| badge("已选", Badge::Pending)))
        .push(state)
        .spacing(4)
        .align_y(iced::Center)
}

pub(in crate::gui) fn view(shell: &Shell) -> Element<'_, Message> {
    let runtime = shell.started.as_ref().unwrap();
    let devices = &shell.devices;
    let edit = color_extraction::edit_screen(&runtime.snapshot.screen);
    let channels: Vec<_> = if let Some(screen) = edit {
        screen
            .draft
            .channels
            .iter()
            .map(|c| (&c.channel_id, &c.display_name))
            .collect()
    } else {
        shell
            .home_channels
            .iter()
            .map(|c| (&c.channel_id, &c.display_name))
            .collect()
    };
    let ready = !operator_editor::editor_locked(shell);
    let action = |a| ready.then_some(Message::Pair(a));
    let mut list = column![].spacing(8);
    for (index, (id, name)) in channels.iter().copied().enumerate() {
        let end = End::Channel(id.clone());
        let peer = devices.selected.get(id).map(String::as_str);
        let invalid = devices.invalid.contains(id);
        let mut item = column![
            style::section_title(format!("{}. {} · {}", index + 1, name, id.as_str())),
            assignment_status(peer, devices.focus.as_ref() == Some(&end), invalid).wrap(),
        ]
        .spacing(4);
        if invalid {
            item = item.push(style::warning("采集中断，请换配后重新分配或撤销分配"));
        } else if peer.is_none()
            && views::capture_interrupted(runtime.snapshot.camera_status.get(id).map(|s| s.actor))
        {
            item = item.push(style::warning("采集中断，请重新选择设备"));
        }
        let mut tools = assignment_tools(devices, end, ready);
        if edit.is_some() {
            tools = tools.push(style::danger_action(
                "删除通道",
                ready.then(|| Message::SubmitMutation(EditRequest::RemoveChannel(id.clone()))),
            ));
        }
        list = list.push(style::plain_panel(item.push(tools.wrap())));
    }
    if edit.is_some() {
        let form = &shell.channel_form;
        list = list.push(style::panel(
            "修改方案通道 · 独立提交",
            column![
                style::muted("ID 必须唯一，展示名可修改"),
                text_input("新增通道 ID", &form.id)
                    .on_input_maybe(ready.then_some(|v| Message::Channel(channels::Action::Id(v)))),
                text_input("通道展示名", &form.name).on_input_maybe(
                    ready.then_some(|v| Message::Channel(channels::Action::Name(v)))
                ),
                style::action(
                    "添加通道",
                    ready.then_some(Message::Channel(channels::Action::Insert))
                )
            ]
            .spacing(4),
        ));
    }
    let done = devices.selected.len().saturating_sub(devices.invalid.len());
    let title = if edit.is_some() {
        "编辑配对"
    } else {
        "生产准备 · 通道只读"
    };
    let hint = match &devices.focus {
        Some(End::Channel(id)) => format!("已选通道 {}，请在右栏分配设备或互换。", id.as_str()),
        Some(End::Device(key)) => format!("已选设备 {key}，请在左栏分配到通道或互换。"),
        None if !devices.invalid.is_empty() => {
            "分配失效：点“换配”后在对端重新分配，或撤销分配。".into()
        }
        None => "先选择通道或设备，再到另一栏分配。已分配项可点“换配”；分批预览不清除分配。".into(),
    };
    let mut header = column![
        row![
            container(
                row![
                    style::section_title(format!(
                        "{title} · 本轮已分配 {done}/{} 路",
                        channels.len()
                    )),
                    style::action("刷新设备", action(Action::Refresh(true))),
                    style::muted(texts::command_status_text(runtime.snapshot.command_status))
                ]
                .spacing(12)
                .align_y(iced::Center)
                .wrap()
            )
            .width(Fill),
            style::exit_action(edit.is_none() || ready)
        ]
        .spacing(8),
        style::body(hint).color(style::PRIMARY),
    ]
    .spacing(4);
    if devices.changed_scheme {
        header = header.push(style::warning("方案已更改，请刷新设备以重新查询生产通道。"));
    }
    if let Some(error) = &devices.error {
        header = header.push(style::warning(error));
    }
    let grid = Responsive::new(move |size| {
        let width = if devices.zoom.is_some() {
            size.width
        } else {
            (size.width - 16.) / (size.width / 360.).floor().max(1.) - 8.
        };
        let mut grid = row![].spacing(8);
        for device in &devices.available {
            let key = &device.device_id;
            if devices.zoom.as_ref().is_some_and(|d| d != key) {
                continue;
            }
            grid = grid.push(card(shell, device, width.max(1.)));
        }
        if devices.available.is_empty() {
            grid = grid.push(style::muted("未发现设备，请连接后刷新。"));
        }
        scrollable(grid.wrap()).height(Fill).into()
    });
    let confirm = if edit.is_some() {
        action(Action::Apply).filter(|_| devices.invalid.is_empty())
    } else {
        (ready && devices.bindings(&shell.home_channels).is_some())
            .then_some(Message::EnterProduction)
    };
    let (confirm_hint, cancel_hint) = if edit.is_some() {
        (
            "确认本轮分配，未分配通道将离线。",
            "取消本轮分配，不撤销已提交的通道增删。",
        )
    } else {
        (
            "全部通道同时可用才能确认，确认后将进入生产。",
            "取消本轮分配并返回主页。",
        )
    };
    let base = column![
        header,
        row![
            column![
                style::section_title("通道"),
                scrollable(list).width(Fill).height(Fill)
            ]
            .spacing(8)
            .width(Length::FillPortion(1)),
            rule::vertical(2).style(|theme| rule::Style {
                color: style::LINE_STRONG,
                ..rule::default(theme)
            }),
            column![
                style::section_title("设备"),
                container(grid).width(Fill).height(Fill)
            ]
            .spacing(8)
            .width(Length::FillPortion(2))
        ]
        .spacing(12)
        .height(Fill),
        row![
            tooltip(
                style::primary_action("确认分配", confirm),
                style::caption(confirm_hint),
                tooltip::Position::Top
            )
            .style(style::panel_style),
            tooltip(
                style::action("取消配对", action(Action::Cancel)),
                style::caption(cancel_hint),
                tooltip::Position::Top
            )
            .style(style::panel_style)
        ]
        .spacing(8)
        .wrap()
    ]
    .spacing(8)
    .padding(12)
    .height(Fill);
    let base = stack![base];
    if !devices.refresh_prompt {
        return base.into();
    }
    let prompt = container(
        style::plain_panel(
            column![
                style::section_title("刷新设备？"),
                style::body("将停止临时预览并清除本轮暂存分配，保留有效的正式绑定。"),
                row![
                    style::action("取消刷新", action(Action::Refresh(false))),
                    style::danger_action("确认刷新", action(Action::Restart))
                ]
                .spacing(8)
            ]
            .spacing(12),
        )
        .max_width(460),
    )
    .center(Fill)
    .style(|_| container::background(iced::Color::from_rgba(0., 0., 0., 0.32)));
    base.push(layout::shield(prompt, Fill)).into()
}
fn card<'a>(shell: &'a Shell, device: &CameraDeviceSummary, width: f32) -> Element<'a, Message> {
    let devices = &shell.devices;
    let snapshot = &shell.started.as_ref().unwrap().snapshot;
    let key = &device.device_id;
    let action = |a| (!operator_editor::editor_locked(shell)).then_some(Message::Pair(a));
    let owner = devices.owner(key);
    let end = End::Device(key.clone());
    let invalid = owner.is_some_and(|id| devices.invalid.contains(id));
    let preview = snapshot
        .pairing_status
        .as_ref()
        .filter(|p| Some(p.pairing_id) == devices.pairing)
        .and_then(|p| p.previews.get(key));
    let active = preview.is_some_and(|s| s.actor == CameraActorProjection::Capturing);
    let frame = devices.previews.get(key).and_then(|p| p.image.as_ref());
    let status = match preview {
        None => "未在预览",
        Some(_) if active && frame.is_none() => "等待首帧",
        Some(s) => texts::camera_status_text(Some(s.actor)),
    };
    let picture: Element<'_, Message> = if let Some(frame) = frame {
        image(frame.handle.clone())
            .width(Fill)
            .height(Fill)
            .content_fit(iced::ContentFit::Contain)
            .into()
    } else {
        container(style::muted("暂无画面")).center(Fill).into()
    };
    let (icon, hint) = if devices.zoom.is_some() {
        (Icon::Restore, "返回网格")
    } else {
        (Icon::Maximize, "放大")
    };
    let tone = if views::capture_interrupted(preview.map(|s| s.actor)) {
        Badge::Pending
    } else {
        Badge::Neutral
    };
    let mut body = column![
        row![
            style::section_title(format!("{} · {key}", device.display_name)).width(Fill),
            icon_button(icon, hint, action(Action::Zoom(key.clone())))
        ]
        .align_y(iced::Center),
        assignment_status(
            owner.map(ChannelId::as_str),
            devices.focus.as_ref() == Some(&end),
            invalid
        )
        .push(badge(status, tone))
        .wrap(),
        container(picture)
            .height((width * 0.55).min(540.))
            .width(Fill)
    ]
    .spacing(4);
    if let Some(error) = devices.preview_error(key) {
        body = body.push(style::warning(error));
    }
    if owner.is_some()
        && owner == devices.failed_channel.as_ref()
        && let Some(error) = &devices.error
    {
        body = body.push(style::warning(error));
    }
    let buttons = assignment_tools(devices, end, !operator_editor::editor_locked(shell))
        .push(style::action(
            if active {
                "停止预览"
            } else {
                "启动预览"
            },
            action(Action::Preview(key.clone(), !active)),
        ))
        .wrap();
    style::plain_panel(body.push(buttons)).width(width).into()
}
