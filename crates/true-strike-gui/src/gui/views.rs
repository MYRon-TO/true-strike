use super::*;

use super::leave::LeaveState;
use super::texts::{camera_status_text, command_status_text, inspection_status_text};
use iced::widget::{Stack, column, row, scrollable};

/// Widest allowed content column on the home screen.
const HOME_MAX_WIDTH: f32 = 680.0;

pub(super) fn view(shell: &Shell) -> Element<'_, Message> {
    if shell.shutdown == GuiShutdownState::Waiting {
        return centered_message("True Strike", "系统正在关闭…");
    }
    let Some(runtime) = shell.started.as_ref() else {
        return centered_message("True Strike", "正在启动…");
    };
    if let Some(state) = shell.leave_state {
        return leave_confirmation_view(state, shell.leave_save_error.as_deref());
    }

    let header = container(
        row![
            style::page_title("True Strike"),
            style::body(format!(
                "检查：{}",
                inspection_status_text(&runtime.snapshot.inspection_status)
            )),
            style::body(format!(
                "操作：{}",
                command_status_text(runtime.snapshot.command_status)
            )),
        ]
        .spacing(20)
        .align_y(iced::Alignment::Center)
        .wrap(),
    )
    .style(style::panel_style)
    .padding([8, 14])
    .width(Length::Fill);

    let body = match &runtime.snapshot.screen {
        Screen::Unavailable => centered_message_body("正在启动…"),
        Screen::Home => home_view(shell),
        Screen::Edit(screen) => workspace::view(shell, screen),
        Screen::Production(screen) => production_view(shell, screen),
    };

    let base: Element<'_, Message> = if matches!(runtime.snapshot.screen, Screen::Edit(_)) {
        body
    } else {
        container(
            column![
                header,
                container(body).width(Length::Fill).height(Length::Fill),
                row![style::action("退出", Some(Message::Exit))],
            ]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    };

    match shell.notice.as_deref().filter(|notice| !notice.is_empty()) {
        Some(notice) => Stack::with_children([base, style::toast(notice).into()])
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        None => base,
    }
}

fn centered_message(title: &str, message: &str) -> Element<'static, Message> {
    container(
        style::plain_panel(
            column![style::page_title(title), style::muted(message)]
                .spacing(10)
                .width(Length::Fill)
                .align_x(iced::Alignment::Center),
        )
        .max_width(520),
    )
    .padding(24)
    .center(Length::Fill)
    .into()
}

fn centered_message_body(message: &str) -> Element<'static, Message> {
    container(style::muted(message)).center(Length::Fill).into()
}

fn home_view(shell: &Shell) -> Element<'_, Message> {
    let candidate = shell
        .candidate_path
        .as_ref()
        .map_or_else(|| "尚未选择方案".into(), |path| path.display().to_string());
    let ready = !shell.command_in_flight && !shell.dialog_open;
    let files = column![
        style::body(candidate),
        row![
            style::action("选择方案", ready.then_some(Message::ChooseFile)),
            style::primary_action(
                "离线编辑",
                (ready && shell.candidate_path.is_some()).then_some(Message::EnterEdit),
            ),
        ]
        .spacing(8),
    ]
    .spacing(8);
    let create = column![
        style::muted("首个通道 ID / 展示名。初始规则 always_pass：整件检查执行完成即合格，请在生产前配置判定规则。"),
        row![
            text_input("通道 ID", &shell.first_channel_id).on_input(Message::FirstChannelId),
            text_input("通道展示名", &shell.first_channel_name).on_input(Message::FirstChannelName),
            style::action("新建", ready.then_some(Message::CreateFile)),
        ].spacing(8),
    ].spacing(8);
    let mut content = column![
        style::page_title("主页"),
        style::panel("当前产品方案", files),
        style::panel("新建单通道方案", create),
    ]
    .spacing(12);
    if shell.candidate_path.is_some() {
        let mut controls = column![
            row![
                style::action("查询生产通道", ready.then_some(Message::ListChannels)),
                style::action(
                    "枚举 / 刷新摄像头",
                    (ready && !shell.home_channels.is_empty()).then_some(Message::EnumerateCameras)
                ),
            ]
            .spacing(8)
        ]
        .spacing(8);
        for channel in &shell.home_channels {
            controls = controls
                .push(style::body(format!(
                    "{} ({})",
                    channel.display_name,
                    channel.channel_id.as_str()
                )))
                .push(device_picker(&shell.devices, &channel.channel_id));
        }
        controls = controls.push(style::primary_action(
            "进入生产模式",
            (ready && shell.devices.bindings(&shell.home_channels).is_some())
                .then_some(Message::EnterProduction),
        ));
        content = content.push(style::panel("生产 · 每路手动选择不同设备", controls));
    }
    scrollable(
        container(content.width(Length::Fill).max_width(HOME_MAX_WIDTH))
            .padding(4)
            .center_x(Length::Fill),
    )
    .direction(iced::widget::scrollable::Direction::Vertical(
        iced::widget::scrollable::Scrollbar::new(),
    ))
    .height(Length::Fill)
    .into()
}

#[derive(Clone, PartialEq)]
pub(super) struct DeviceOption(pub CameraDeviceSummary);

impl fmt::Display for DeviceOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.0.display_name, self.0.device_id)
    }
}

pub(super) fn device_picker(
    choices: &DeviceChoices,
    channel: &ChannelId,
) -> Element<'static, Message> {
    let options: Vec<_> = choices
        .available
        .iter()
        .cloned()
        .map(DeviceOption)
        .collect();
    let selected = options
        .iter()
        .find(|item| Some(&item.0.device_id) == choices.selected.get(channel))
        .cloned();
    let channel = channel.clone();
    let generation = choices.generation;
    iced::widget::pick_list(options, selected, move |item| {
        Message::SelectCamera(generation, channel.clone(), item.0.device_id)
    })
    .placeholder("请选择摄像头")
    .width(Length::Fill)
    .into()
}

fn production_view<'a>(
    shell: &'a Shell,
    screen: &'a crate::app_controller::snapshot::ProductionScreenSnapshot,
) -> Element<'a, Message> {
    iced::widget::Responsive::new(move |size| production_content(shell, screen, size.width)).into()
}

fn production_content<'a>(
    shell: &'a Shell,
    screen: &'a crate::app_controller::snapshot::ProductionScreenSnapshot,
    available_width: f32,
) -> Element<'a, Message> {
    let status = &shell.started.as_ref().unwrap().snapshot.camera_status;
    let columns = if available_width >= 1080.0 { 2 } else { 1 };
    let mut grid = column![].spacing(8);
    for channels in screen.channels.chunks(columns) {
        let mut tiles = row![].spacing(8);
        for channel in channels {
            let id = &channel.channel_id;
            let selected = stage_selection::production_stage(&shell.production_stages, channel);
            let mut stages = row![].spacing(4);
            for stage in &channel.stages {
                let active = selected == Some(&stage.stage_id);
                stages = stages.push(style::choice_action(
                    production_stage_label(stage, active),
                    Some(Message::SelectProductionStage(
                        id.clone(),
                        stage.stage_id.clone(),
                    )),
                    active,
                ));
            }
            let title = format!(
                "{} ({}) · {}",
                channel.display_name,
                id.as_str(),
                camera_status_text(status.get(id).map(|s| s.actor))
            );
            tiles = tiles.push(
                style::panel(
                    title,
                    column![
                        container(roi::preview(
                            shell.previews.get(id).and_then(|p| p.image.clone()),
                            roi::authoritative_production_roi(channel, selected),
                            None,
                            false,
                            false
                        ))
                        .width(Length::Fill)
                        .height(if screen.channels.len() == 1 { 420 } else { 240 }),
                        stages.wrap()
                    ]
                    .spacing(4),
                )
                .width(Length::Fill),
            );
        }
        grid = grid.push(tiles.width(Length::Fill));
    }
    let preview = scrollable(grid).height(Length::Fill);
    let result = style::panel(
        "检查状态与结果",
        column![
            style::muted(format!(
                "当前状态：{}",
                inspection_status_text(&shell.started.as_ref().unwrap().snapshot.inspection_status)
            )),
            scrollable(result_views::presentation_view(shell))
                .width(Length::Fill)
                .height(Length::Fill),
        ]
        .spacing(8)
        .width(Length::Fill),
    )
    .height(Length::Fill);

    column![
        style::plain_panel(
            row![
                column![
                    style::page_title("生产模式"),
                    style::muted(format!("方案：{}", screen.scheme_name)),
                    style::muted(format!("修订号：{}", screen.scheme_revision)),
                ]
                .spacing(3),
                row![
                    style::primary_action(
                        "生产检查（空格）",
                        (!shell.command_in_flight).then_some(Message::StartInspection),
                    ),
                    style::action(
                        "返回主页",
                        (!shell.command_in_flight).then_some(Message::ReturnHome),
                    ),
                ]
                .spacing(8),
            ]
            .spacing(24)
            .wrap(),
        ),
        {
            let wide = available_width >= 900.0;
            let panels = row![
                preview.width(if wide {
                    Length::Fill
                } else {
                    Length::Fixed(480.0)
                }),
                result.width(360),
            ]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill);

            let panels: Element<'a, Message> = if wide {
                panels.into()
            } else {
                scrollable(panels)
                    .direction(iced::widget::scrollable::Direction::Horizontal(
                        iced::widget::scrollable::Scrollbar::new(),
                    ))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            };
            panels
        },
    ]
    .spacing(12)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

pub(super) fn production_stage_label(
    stage: &crate::app_controller::snapshot::ProductionStagePreview,
    selected: bool,
) -> String {
    format!(
        "{}{} · stage_id: {} · 已启用",
        if selected { "▶ " } else { "" },
        stage.display_name,
        stage.stage_id.as_str()
    )
}

fn leave_confirmation_view<'a>(
    state: LeaveState,
    save_error: Option<&'a str>,
) -> Element<'a, Message> {
    let content = match state {
        LeaveState::Confirming(_) => column![
            style::page_title("存在未保存修改"),
            style::body("请选择如何处理已提交但尚未保存的草稿修改。"),
            style::error(save_error.unwrap_or("")),
            row![
                style::primary_action("保存并继续", Some(Message::LeaveSave)),
                style::action("放弃修改并继续", Some(Message::LeaveDiscard)),
                style::action("取消", Some(Message::LeaveCancel)),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(12)
        .width(Length::Fill)
        .align_x(iced::Alignment::Center),
        LeaveState::Saving(_) => column![
            style::page_title("正在保存"),
            style::body("保存成功后将继续原操作。"),
        ]
        .spacing(12)
        .width(Length::Fill)
        .align_x(iced::Alignment::Center),
    };
    container(
        style::plain_panel(content)
            .width(Length::Fill)
            .max_width(560),
    )
    .padding(24)
    .width(Length::Fill)
    .height(Length::Fill)
    .center(Length::Fill)
    .into()
}
