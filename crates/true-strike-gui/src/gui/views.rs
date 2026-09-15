use super::*;

use super::leave::LeaveState;
use super::texts::{camera_status_text, command_status_text, inspection_status_text};
use iced::widget::{column, row};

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

    let header = row![
        text("True Strike").size(28),
        text(format!(
            "摄像头：{}",
            camera_status_text(runtime.snapshot.camera_status)
        )),
        text(format!(
            "检查：{}",
            inspection_status_text(&runtime.snapshot.inspection_status)
        )),
        text(format!(
            "操作：{}",
            command_status_text(runtime.snapshot.command_status)
        )),
    ]
    .spacing(20)
    .align_y(iced::Alignment::Center)
    .wrap();

    let body = match &runtime.snapshot.screen {
        Screen::Unavailable => centered_message_body("正在启动…"),
        Screen::Home => home_view(shell),
        Screen::Edit(screen) => edit_views::edit_view(shell, screen),
        Screen::Production(screen) => production_view(shell, screen),
    };
    let notice = shell.notice.as_deref().unwrap_or("");
    container(
        column![
            header,
            text(notice),
            container(body).width(Length::Fill).height(Length::Fill),
            row![button("退出").on_press(Message::Exit)]
        ]
        .spacing(12),
    )
    .padding(20)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn centered_message(title: &str, message: &str) -> Element<'static, Message> {
    container(column![text(title.to_owned()).size(28), text(message.to_owned())].spacing(12))
        .padding(24)
        .center(Length::Fill)
        .into()
}

fn centered_message_body(message: &str) -> Element<'static, Message> {
    container(text(message.to_owned()))
        .center(Length::Fill)
        .into()
}

fn home_view(shell: &Shell) -> Element<'_, Message> {
    let candidate = shell
        .candidate_path
        .as_ref()
        .map_or_else(|| "尚未选择方案".into(), |path| path.display().to_string());
    let mut device_list = column![].spacing(6);
    for device in &shell.camera_devices {
        let selected = shell.camera_device_id.as_deref() == Some(device.device_id.as_str());
        let label = if selected {
            format!("● {}", device.display_name)
        } else {
            format!("○ {}", device.display_name)
        };
        device_list = device_list.push(button(text(label)).on_press_maybe(
            (!shell.command_in_flight).then(|| Message::SelectCamera(device.device_id.clone())),
        ));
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
    let camera_controls: Element<'_, Message> = if has_path {
        column![
            text(format!("摄像头选择：{camera_state}")).size(18),
            button(if shell.camera_devices.is_empty() {
                "枚举摄像头"
            } else {
                "刷新摄像头"
            })
            .on_press_maybe((!shell.command_in_flight).then_some(Message::EnumerateCameras)),
            device_list,
            row![
                button("使用所选摄像头进入编辑模式")
                    .on_press_maybe(can_connect.then_some(Message::EnterEdit)),
                button("使用所选摄像头进入生产模式")
                    .on_press_maybe(can_connect.then_some(Message::EnterProduction)),
            ]
            .spacing(12)
            .wrap(),
        ]
        .spacing(8)
        .into()
    } else {
        column![].into()
    };
    let content = column![
        text("主页").size(28),
        text("当前候选配置文件").size(18),
        container(text(candidate)).padding(12).width(Length::Fill),
        button("选择方案").on_press_maybe(
            (!shell.dialog_open && !shell.command_in_flight).then_some(Message::ChooseFile)
        ),
        camera_controls,
    ]
    .spacing(14)
    .max_width(680);
    scrollable(container(content).padding(24).center_x(Length::Fill))
        .direction(iced::widget::scrollable::Direction::Both {
            vertical: iced::widget::scrollable::Scrollbar::new(),
            horizontal: iced::widget::scrollable::Scrollbar::new(),
        })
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
        column![text("没有启用的阶段")].spacing(8)
    } else {
        screen.stages.iter().fold(
            column![text("启用阶段").size(20)].spacing(8),
            |list, stage| {
                let selected = shell.stage_selection.selected() == Some(&stage.stage_id);
                let label = production_stage_label(stage, selected);
                list.push(
                    button(text(label))
                        .width(Length::Fill)
                        .on_press(Message::SelectStage(stage.stage_id.clone())),
                )
            },
        )
    };

    let preview = column![
        text("实时预览").size(20),
        roi::preview(
            shell.preview.clone(),
            roi::authoritative_production_roi(screen, shell.stage_selection.selected()),
            None,
            false,
            false,
            shell.result_flash.tone(),
        )
    ]
    .spacing(8)
    .width(Length::Fill)
    .height(Length::Fill);
    let result = column![
        text("检查状态与结果").size(20),
        text(format!(
            "当前状态：{}",
            inspection_status_text(&shell.started.as_ref().unwrap().snapshot.inspection_status)
        )),
        result_views::presentation_view(
            screen.presentation.as_deref(),
            shell.presentation.as_ref()
        ),
    ]
    .spacing(8);

    column![
        row![
            column![
                text("生产模式").size(28),
                text(format!("方案：{}", screen.scheme_name)),
                text(format!("修订号：{}", screen.scheme_revision)),
            ]
            .spacing(3),
            row![
                button("生产检查")
                    .on_press_maybe((!shell.command_in_flight).then_some(Message::StartInspection)),
                button("返回主页")
                    .on_press_maybe((!shell.command_in_flight).then_some(Message::ReturnHome)),
            ]
            .spacing(8),
        ]
        .spacing(24)
        .wrap(),
        {
            let wide = available_width >= 1_180.0;
            let panels = row![
                container(scrollable(stages).width(Length::Fill).height(Length::Fill))
                    .padding(10)
                    .width(280)
                    .height(Length::Fill),
                container(preview)
                    .padding(10)
                    .width(if wide {
                        Length::Fill
                    } else {
                        Length::Fixed(480.0)
                    })
                    .height(Length::Fill),
                container(scrollable(result).width(Length::Fill).height(Length::Fill))
                    .padding(10)
                    .width(360)
                    .height(Length::Fill),
            ]
            .spacing(12)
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
            text("存在未保存修改").size(24),
            text("请选择如何处理已提交但尚未保存的草稿修改。"),
            text(notice.unwrap_or("")),
            row![
                button("保存并继续").on_press(Message::LeaveSave),
                button("放弃修改并继续").on_press(Message::LeaveDiscard),
                button("取消").on_press(Message::LeaveCancel),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(12),
        LeaveState::Saving(_) => {
            column![text("正在保存").size(24), text("保存成功后将继续原操作。"),].spacing(12)
        }
    };
    container(
        scrollable(content).direction(iced::widget::scrollable::Direction::Both {
            vertical: iced::widget::scrollable::Scrollbar::new(),
            horizontal: iced::widget::scrollable::Scrollbar::new(),
        }),
    )
    .padding(24)
    .center(Length::Fill)
    .into()
}
