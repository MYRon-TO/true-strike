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
            container(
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
                .wrap()
            )
            .width(Length::Fill),
            style::exit_action(true)
        ]
        .spacing(8),
    )
    .style(style::panel_style)
    .padding([8, 14])
    .width(Length::Fill);

    let body = match &runtime.snapshot.screen {
        Screen::Unavailable => centered_message_body("正在启动…"),
        Screen::Home if shell.devices.pairing.is_some() => pairing::view(shell),
        Screen::Home => home_view(shell),
        Screen::Edit(screen) => workspace::view(shell, screen),
        Screen::Production(screen) => production_view(shell, screen),
    };

    let base: Element<'_, Message> = if matches!(
        runtime.snapshot.screen,
        Screen::Edit(_) | Screen::Production(_)
    ) || shell.devices.pairing.is_some()
    {
        body
    } else {
        container(
            column![
                header,
                container(body).width(Length::Fill).height(Length::Fill),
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

    let mut layers = Stack::new().push(base);
    if let Some(notice) = shell.notice.as_deref().filter(|notice| !notice.is_empty()) {
        layers = layers.push(style::toast(notice));
    }
    layers.width(Length::Fill).height(Length::Fill).into()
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
            style::action(
                "生产准备",
                (ready && shell.candidate_path.is_some()).then_some(Message::ListChannels)
            ),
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
    let content = column![
        style::page_title("主页"),
        style::panel("当前产品方案", files),
        style::panel("新建单通道方案", create),
    ]
    .spacing(12);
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

pub(super) fn capture_interrupted(actor: Option<CameraActorProjection>) -> bool {
    use crate::camera::message::CameraStopReason::CaptureInterrupted;
    matches!(
        actor,
        Some(
            CameraActorProjection::Stopping(CaptureInterrupted)
                | CameraActorProjection::Stopped(CaptureInterrupted)
        )
    )
}

#[test]
fn production_warns_only_for_capture_interruption() {
    use crate::camera::message::CameraStopReason::{CaptureInterrupted, Requested};
    use CameraActorProjection::{Capturing, NotStarted, Stopped, Stopping};

    for actor in [
        None,
        Some(NotStarted),
        Some(Capturing),
        Some(Stopping(Requested)),
        Some(Stopped(Requested)),
    ] {
        assert!(!capture_interrupted(actor));
    }
    for actor in [Stopping(CaptureInterrupted), Stopped(CaptureInterrupted)] {
        assert!(capture_interrupted(Some(actor)));
    }
}

pub(super) fn production_content<'a>(
    shell: &'a Shell,
    screen: &'a crate::app_controller::snapshot::ProductionScreenSnapshot,
    available_width: f32,
) -> Element<'a, Message> {
    let snapshot = &shell.started.as_ref().unwrap().snapshot;
    let wide = available_width >= 860.;
    let columns = if available_width >= 1080. || (!wide && available_width >= 680.) {
        2
    } else {
        1
    };
    let mut interrupted = false;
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
            let camera = snapshot.camera_status.get(id);
            let image = frames::live_image(&shell.previews, id, camera).cloned();
            let state = match camera.map(|s| s.actor) {
                Some(CameraActorProjection::Capturing) if image.is_none() => {
                    style::muted("等待画面")
                }
                Some(CameraActorProjection::Capturing) => style::muted("实时"),
                other if capture_interrupted(other) => {
                    interrupted = true;
                    style::warning(camera_status_text(other))
                }
                other => style::muted(camera_status_text(other)),
            };
            let title = format!("{} ({})", channel.display_name, id.as_str());
            tiles = tiles.push(
                style::plain_panel(
                    column![
                        row![style::section_title(title), state]
                            .align_y(iced::Alignment::Center)
                            .spacing(8)
                            .wrap(),
                        container(roi::preview(
                            image,
                            roi::authoritative_production_roi(channel, selected),
                            None,
                            false,
                            None
                        ))
                        .width(Length::Fill)
                        .height(if !wide {
                            160
                        } else if screen.channels.len() == 1 {
                            420
                        } else {
                            240
                        }),
                        stages.wrap()
                    ]
                    .spacing(4),
                )
                .width(Length::Fill),
            );
        }
        grid = grid.push(tiles.width(Length::Fill));
    }
    let preview = scrollable(grid).width(Length::Fill).height(Length::Fill);
    let (current, review) = result_views::production(shell, screen);
    let review = style::plain_panel(review)
        .height(Length::Fill)
        .width(if wide {
            Length::FillPortion(2)
        } else {
            Length::Fill
        });
    // Row and Column share iced's stateless tree tag. Keep both scrollables at
    // the same child indices across the breakpoint, including during alerts.
    let panels: Element<'_, Message> = if wide {
        row![preview.width(Length::FillPortion(3)), review]
            .spacing(12)
            .into()
    } else {
        column![preview, review].spacing(12).into()
    };
    let controls = column![
        style::section_title(format!(
            "生产 · {} · 修订 {}",
            screen.scheme_name, screen.scheme_revision
        )),
        row![
            style::primary_action(
                "整件检查（空格）",
                shell
                    .can_start_production()
                    .then_some(Message::StartInspection)
            ),
            style::action(
                "返回主页",
                (!shell.command_in_flight).then_some(Message::ReturnHome)
            ),
        ]
        .spacing(8)
        .wrap(),
    ]
    .spacing(4);
    let header: Element<'_, Message> = if available_width >= 740. {
        row![
            container(controls).width(Length::Fill),
            container(current).width(Length::Fill)
        ]
        .spacing(12)
        .into()
    } else {
        column![controls, current].spacing(8).into()
    };
    let activity = &snapshot.inspection_status;
    let header = column![
        row![
            container(header).width(Length::Fill),
            style::exit_action(true)
        ]
        .spacing(8)
    ]
    .spacing(4)
    .push(
        (!matches!(
            activity,
            InspectionStatus::Idle | InspectionStatus::Running(_)
        ))
        .then(|| {
            style::muted(format!(
                "暂不能开始新检查：{}",
                inspection_status_text(activity)
            ))
        }),
    )
    .push(interrupted.then(|| {
        style::warning(
            "采集中断，无法取得新工件。已固定的检查不受影响。请返回主页，重新配对全部通道。",
        )
    }));
    column![style::plain_panel(header), panels]
        .spacing(12)
        .padding(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

pub(super) fn production_stage_label(
    stage: &crate::app_controller::snapshot::ProductionStagePreview,
    selected: bool,
) -> String {
    format!(
        "{}{} ({})",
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
