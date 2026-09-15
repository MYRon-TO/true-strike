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
        return leave_confirmation_view(state, shell.notice.as_deref());
    }

    let header = container(
        row![
            style::page_title("True Strike"),
            style::body(format!(
                "摄像头：{}",
                camera_status_text(runtime.snapshot.camera_status)
            )),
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
        Screen::Edit(screen) => edit_views::edit_view(shell, screen),
        Screen::Production(screen) => production_view(shell, screen),
    };

    let base: Element<'_, Message> = container(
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
    .into();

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
    let mut device_list = column![].spacing(6).width(Length::Fill);
    for device in &shell.camera_devices {
        let selected = shell.camera_device_id.as_deref() == Some(device.device_id.as_str());
        let label = if selected {
            format!("● {}", device.display_name)
        } else {
            format!("○ {}", device.display_name)
        };
        device_list = device_list.push(
            style::choice_action(
                label.as_str(),
                (!shell.command_in_flight).then(|| Message::SelectCamera(device.device_id.clone())),
                selected,
            )
            .width(Length::Fill),
        );
    }
    let camera_state = match shell.home_camera_state {
        HomeCameraState::Unselected => "未选择",
        HomeCameraState::Enumerating => "枚举中",
        HomeCameraState::Ready => "可选择",
        HomeCameraState::Opening => "打开中",
        HomeCameraState::Connected => "已连接",
        HomeCameraState::Failed => "失败",
    };
    let has_path = shell.candidate_path.is_some();
    let can_connect = has_path
        && shell.camera_device_id.is_some()
        && !shell.command_in_flight
        && matches!(
            shell.home_camera_state,
            HomeCameraState::Ready | HomeCameraState::Failed
        );

    let mut content = column![
        style::page_title("主页"),
        style::panel(
            "当前候选配置文件",
            column![
                style::body(candidate),
                row![
                    style::action(
                        "选择方案",
                        (!shell.dialog_open && !shell.command_in_flight)
                            .then_some(Message::ChooseFile),
                    ),
                    style::primary_action(
                        "新建",
                        (!shell.dialog_open && !shell.command_in_flight)
                            .then_some(Message::CreateFile),
                    ),
                ]
                .spacing(8),
            ]
            .spacing(8)
            .width(Length::Fill),
        ),
    ]
    .spacing(12);
    if has_path {
        content = content.push(style::panel(
            "摄像头",
            column![
                style::muted(format!("选择状态：{camera_state}")),
                row![style::action(
                    if shell.camera_devices.is_empty() {
                        "枚举摄像头"
                    } else {
                        "刷新摄像头"
                    },
                    (!shell.command_in_flight).then_some(Message::EnumerateCameras),
                )],
                device_list,
                row![
                    style::primary_action(
                        "使用所选摄像头进入编辑模式",
                        can_connect.then_some(Message::EnterEdit),
                    ),
                    style::action(
                        "使用所选摄像头进入生产模式",
                        can_connect.then_some(Message::EnterProduction),
                    ),
                ]
                .spacing(8)
                .wrap(),
            ]
            .spacing(8)
            .width(Length::Fill),
        ));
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
    let stages = if screen.stages.is_empty() {
        column![style::muted("没有启用的阶段")]
            .spacing(8)
            .width(Length::Fill)
    } else {
        screen
            .stages
            .iter()
            .fold(column![].spacing(6).width(Length::Fill), |list, stage| {
                let selected = shell.stage_selection.selected() == Some(&stage.stage_id);
                let label = production_stage_label(stage, selected);
                list.push(
                    style::choice_action(
                        label.as_str(),
                        Some(Message::SelectStage(stage.stage_id.clone())),
                        selected,
                    )
                    .width(Length::Fill),
                )
            })
    };

    let preview = style::panel(
        "实时预览",
        container(roi::preview(
            shell.preview.clone(),
            roi::authoritative_production_roi(screen, shell.stage_selection.selected()),
            None,
            false,
            false,
            shell.result_flash.tone(),
        ))
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .height(Length::Fill);
    let result = style::panel(
        "检查状态与结果",
        column![
            style::muted(format!(
                "当前状态：{}",
                inspection_status_text(&shell.started.as_ref().unwrap().snapshot.inspection_status)
            )),
            scrollable(result_views::presentation_view(
                screen.presentation.as_deref(),
                shell.presentation.as_ref()
            ))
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
            let wide = available_width >= 1_180.0;
            let panels = row![
                style::panel(
                    "启用阶段",
                    scrollable(stages).width(Length::Fill).height(Length::Fill)
                )
                .width(280)
                .height(Length::Fill),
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

fn leave_confirmation_view<'a>(state: LeaveState, notice: Option<&'a str>) -> Element<'a, Message> {
    let content = match state {
        LeaveState::Confirming(_) => column![
            style::page_title("存在未保存修改"),
            style::body("请选择如何处理已提交但尚未保存的草稿修改。"),
            style::muted(notice.unwrap_or("")),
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
