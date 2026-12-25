use super::*;
use iced::{
    Fill,
    widget::{Responsive, column, row, scrollable, stack},
};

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
        let active = runtime.snapshot.camera_status.get(id);
        let current = active.map_or_else(
            || "未配对".into(),
            |s| {
                format!(
                    "{} · {}",
                    s.device_id,
                    texts::camera_status_text(Some(s.actor))
                )
            },
        );
        let focused = match &devices.focus {
            Some(End::Device(d)) => devices.selected.get(id) == Some(d),
            Some(End::Channel(c)) => id == c,
            None => false,
        };
        let staged = devices.selected.get(id).map_or_else(
            || {
                if edit.is_none() {
                    "缺设备"
                } else if active.is_some() {
                    "待解除"
                } else {
                    "离线"
                }
            },
            String::as_str,
        );
        let mut item = column![
            style::choice_action(
                format!("{}. {} · {}", index + 1, name, id.as_str()),
                action(Action::Choose(End::Channel(id.clone()))),
                focused
            )
            .width(Fill),
            style::muted(format!("当前：{current}")),
            style::body(format!("暂存：{staged}"))
        ]
        .spacing(4);
        if devices.invalid.contains(id) {
            item = item.push(style::warning("采集中断，请重选或撤销分配"));
        }
        let mut tools = row![style::action(
            "撤销分配",
            devices
                .selected
                .contains_key(id)
                .then(|| action(Action::Clear(id.clone())))
                .flatten()
        )]
        .spacing(8);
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
    let mut header = column![
        row![
            style::section_title(format!("{title} · 已分配 {done}/{} 路", channels.len())),
            style::action("刷新设备", action(Action::Refresh(true))),
            style::muted(texts::command_status_text(runtime.snapshot.command_status))
        ]
        .spacing(12)
        .align_y(iced::Center)
        .wrap(),
        style::muted(
            "依次选择通道和设备，顺序不限；双方均已分配时互换。可逐台启停预览，分批辨认不清除分配。"
        )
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
            grid = grid.push(card(shell, device, width.max(160.)));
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
    let base = column![
        header,
        row![
            scrollable(list).width(Length::FillPortion(1)).height(Fill),
            container(grid).width(Length::FillPortion(3)).height(Fill)
        ]
        .spacing(12)
        .height(Fill),
        row![
            style::action("取消配对", action(Action::Cancel)),
            style::muted(if edit.is_some() {
                "取消不撤销已提交的通道增删；未分配通道确认后离线。"
            } else {
                "全部通道同时可用才能进入生产。"
            }),
            style::primary_action(
                if edit.is_some() {
                    "确认设备配对"
                } else {
                    "确认并进入生产"
                },
                confirm
            )
        ]
        .spacing(8)
        .align_y(iced::Center)
        .wrap()
    ]
    .spacing(8)
    .padding(12)
    .height(Fill);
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
    stack![base, layout::shield(prompt, Fill)].into()
}
fn card<'a>(shell: &'a Shell, device: &CameraDeviceSummary, width: f32) -> Element<'a, Message> {
    let devices = &shell.devices;
    let snapshot = &shell.started.as_ref().unwrap().snapshot;
    let key = &device.device_id;
    let action = |a| (!operator_editor::editor_locked(shell)).then_some(Message::Pair(a));
    let owner = devices.owner(key);
    let current = snapshot
        .camera_status
        .iter()
        .find(|(_, s)| s.device_id == *key && s.actor == CameraActorProjection::Capturing)
        .map(|(id, _)| id.as_str());
    let focused = match &devices.focus {
        Some(End::Device(d)) => key == d,
        Some(End::Channel(c)) => owner == Some(c),
        None => false,
    };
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
        container(style::muted(status)).center(Fill).into()
    };
    let staged = owner.map_or(
        if current.is_some() {
            "待解除"
        } else {
            "未分配"
        },
        ChannelId::as_str,
    );
    let mut body = column![
        style::choice_action(
            format!("{} · {key}", device.display_name),
            action(Action::Choose(End::Device(key.clone()))),
            focused
        )
        .width(Fill),
        style::body(format!(
            "当前：{} → 暂存：{staged}",
            current.unwrap_or("未配对")
        )),
        container(picture)
            .height((width * 0.55).min(540.))
            .width(Fill),
        style::muted(status)
    ]
    .spacing(4);
    if let Some(error) = devices.errors.get(key) {
        body = body.push(style::warning(error));
    }
    let buttons = row![
        style::action(
            if active {
                "停止预览"
            } else {
                "启动预览"
            },
            action(Action::Preview(key.clone(), !active))
        ),
        style::action(
            if devices.zoom.is_some() {
                "返回网格"
            } else {
                "放大"
            },
            action(Action::Zoom(key.clone()))
        ),
        style::action(
            "撤销分配",
            owner.and_then(|c| action(Action::Clear(c.clone())))
        )
    ]
    .spacing(4)
    .wrap();
    style::plain_panel(body.push(buttons)).width(width).into()
}
