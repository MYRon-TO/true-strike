//! The edit path, live feed and fixed test image are independent selections.
use super::*;
use iced::widget::{column, row};
use roi::LocalRoiSource::*;
use workspace::Action;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Source {
    #[default]
    Live,
    Candidate,
    Test,
}

pub(super) fn show(shell: &mut Shell, source: Source) {
    shell.workspace.source = source;
    if shell.roi_selection.is_dragging() {
        shell.roi_selection.cancel();
    }
    if source != Source::Live {
        shell.workspace.layout.reveal_observation();
    }
}

pub(super) fn preview_panel<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> Element<'a, Message> {
    let source = shell.workspace.source;
    let has_candidate =
        shell.shape_authoring.candidate().is_some() || shell.color_extraction.candidate().is_some();
    let test = screen.presentation.as_deref().and_then(|p| {
        let id = shell
            .workspace
            .test_image
            .as_ref()
            .map(|image| &image.channel)
            .or_else(|| p.frame_set().channel_ids().next())?;
        Some(Message::Workspace(Action::ViewTest(
            p.metadata().inspection_id(),
            id.clone(),
        )))
    });
    let sources = row![
        style::choice_action(
            "实时",
            Some(Message::Workspace(Action::ViewCandidate(false))),
            source == Source::Live
        ),
        style::choice_action(
            if has_candidate {
                "候选 · 待确认"
            } else {
                "候选"
            },
            has_candidate.then_some(Message::Workspace(Action::ViewCandidate(true))),
            source == Source::Candidate
        ),
        style::choice_action(
            screen.presentation.as_ref().map_or_else(
                || "测试".into(),
                |p| format!("测试 #{}", p.metadata().inspection_id().get())
            ),
            test,
            source == Source::Test
        ),
    ]
    .spacing(4)
    .wrap();
    let body = match source {
        Source::Live => live(shell, screen),
        Source::Candidate => candidate(shell, screen),
        Source::Test => test_view(shell, screen),
    };
    column![sources, body]
        .spacing(8)
        .height(Length::Fill)
        .into()
}

fn channel_label(screen: &EditScreenSnapshot, id: &ChannelId) -> String {
    screen
        .draft
        .channels
        .iter()
        .find(|c| &c.channel_id == id)
        .map_or_else(
            || id.as_str().to_owned(),
            |c| format!("{} ({})", c.display_name, id.as_str()),
        )
}

fn candidate<'a>(shell: &Shell, screen: &EditScreenSnapshot) -> Element<'a, Message> {
    let (kind, channel, frame, legend, canvas) = if let Some(c) = shell.shape_authoring.candidate()
    {
        (
            "轮廓",
            c.channel_id(),
            c.token().frame_id(),
            "绿框 搜索区域 · 紫框 外接框 · 青点 候选边缘",
            roi::shape_candidate_preview(c),
        )
    } else if let Some(c) = shell.color_extraction.candidate() {
        (
            "颜色",
            c.channel_id(),
            c.token().frame_id(),
            "绿框 取样区域",
            roi::preview(
                Some(frames::preview_frame_image(c.source_frame())),
                Some((c.stage_id().clone(), c.source_roi.into(), true)),
                None,
                false,
                None,
            ),
        )
    } else {
        return style::muted("候选已失效，请重新提取").into();
    };
    column![
        style::section_title(format!(
            "{kind}候选 · {} · 固定帧 #{} · 待确认 · 只读",
            channel_label(screen, channel),
            frame.get()
        )),
        style::muted(legend),
        canvas
    ]
    .height(Length::Fill)
    .spacing(4)
    .into()
}

fn test_view<'a>(shell: &Shell, screen: &EditScreenSnapshot) -> Element<'a, Message> {
    let (Some(p), Some(source)) = (
        screen.presentation.as_deref(),
        screen.presentation_source.as_ref(),
    ) else {
        return style::muted("暂无测试结果").into();
    };
    let inspection = p.metadata().inspection_id();
    let image = shell
        .workspace
        .test_image
        .as_ref()
        .filter(|i| i.inspection == inspection);
    let mut choices = row![].spacing(4);
    for c in &source.channels {
        choices = choices.push(style::choice_action(
            format!("{} ({})", c.display_name, c.channel_id.as_str()),
            Some(Message::Workspace(Action::ViewTest(
                inspection,
                c.channel_id.clone(),
            ))),
            image.is_some_and(|i| i.channel == c.channel_id),
        ));
    }
    let mut body = column![choices.wrap()].spacing(4).height(Length::Fill);
    let selected = image.and_then(|i| {
        Some((
            i,
            source.channels.iter().find(|c| c.channel_id == i.channel)?,
            p.frame_set().get(&i.channel)?,
        ))
    });
    let Some((image, channel, frame)) = selected else {
        return body
            .push(style::muted(format!(
                "测试 #{} 不含原通道，请重新选择通道",
                inspection.get()
            )))
            .into();
    };
    let scope = match p.metadata().scope() {
        InspectionScope::Channel(_) => "单路",
        InspectionScope::Workpiece => "整件",
    };
    let output = result_views::channel_output(p, &image.channel);
    body = body.push(style::section_title(format!(
        "{scope}测试 #{} · {} ({}) · 固定帧 #{} · 只读",
        inspection.get(),
        channel.display_name,
        image.channel.as_str(),
        image.frame_id.get()
    )));
    if output.is_some_and(|o| matches!(&o.visualization, crate::inspection::result::Visualization::Primitives(items) if !items.is_empty())) {
        body = body.push(style::muted("黄框 搜索区域 · 蓝点 预期轮廓 · 绿点 最佳匹配 · 红点 缺失部分"));
    }
    body.push(roi::inspection_preview(frame, output, image.handle.clone()))
        .into()
}

pub(super) fn unavailable_status(actor: Option<CameraActorProjection>) -> &'static str {
    match actor {
        None => "未配对",
        Some(CameraActorProjection::Capturing) => "正在等待首帧",
        _ => texts::camera_status_text(actor),
    }
}

fn live<'a>(shell: &Shell, screen: &EditScreenSnapshot) -> Element<'a, Message> {
    let live = shell.workspace.live.as_ref();
    let mut choices = row![].spacing(4);
    for c in &screen.draft.channels {
        choices = choices.push(style::choice_action(
            c.display_name.clone(),
            Some(Message::Workspace(Action::Live(c.channel_id.clone()))),
            live == Some(&c.channel_id),
        ));
    }
    // Cap at two single-line rows without reserving extra space for a single row.
    let choices = container(iced::widget::scrollable(choices.wrap()).spacing(4)).max_height(68);
    let mut body = column![choices].spacing(4).height(Length::Fill);
    let Some(id) = live else {
        return body.push(style::muted("实时 · 请选择通道")).into();
    };
    let channel = channel_label(screen, id);
    let camera = shell
        .started
        .as_ref()
        .and_then(|r| r.snapshot.camera_status.get(id));
    let actor = camera.map(|s| s.actor);
    let Some(image) = frames::live_image(&shell.previews, id, camera).cloned() else {
        let status = unavailable_status(actor);
        body = body.push(style::section_title(format!("实时 · {channel} · {status}")));
        if actor != Some(CameraActorProjection::Capturing) {
            body = body.push(pairing::edit_button(shell, "配对设备"));
        }
        return body.into();
    };
    let Some((stage, source)) = interaction::target(shell, screen) else {
        return body
            .push(style::section_title(format!("实时 · {channel} · 只读")))
            .push(roi::preview(Some(image), None, None, false, None))
            .into();
    };
    let shape = matches!(source, NewShape { .. } | ExistingShape);
    let region = if shape {
        "搜索区域"
    } else {
        "检测区域"
    };
    let name = if shell.new_stage_editor.is_some() {
        "新建阶段"
    } else {
        screen
            .draft
            .channels
            .iter()
            .find(|c| &c.channel_id == id)
            .and_then(|c| c.stages.iter().find(|s| s.stage_id == stage))
            .map_or(stage.as_str(), |s| s.display_name.as_str())
    };
    let committed =
        roi::preview_authoritative_roi(screen, live, Some(&stage), shell.new_stage_editor);
    let pending = match source {
        NewColor { .. } => shell.insert_form.roi().ok(),
        ExistingColor => shell
            .edit_form
            .as_ref()
            .and_then(|f| f.stages.iter().find(|s| s.stage_id == stage))
            .and_then(|s| s.parameters.as_ref())
            .and_then(|f| f.roi().ok()),
        NewShape { .. } | ExistingShape => shell.shape_form.roi().ok(),
    }
    .map(Into::into)
    .filter(|r| committed.as_ref().is_none_or(|(_, c, _)| c != r));
    let drag = match &shell.roi_selection {
        RoiSelection::Dragging { image, .. } => {
            Some((*image, shell.roi_selection.temporary_rect()))
        }
        _ => None,
    };
    let editable = interaction::editable(shell);
    let mode = if editable { "可框选" } else { "只读" };
    body.push(style::section_title(format!(
        "实时 · {channel} › {name} · {region} · {mode}"
    )))
    .push(style::muted(
        "绿框 已提交（灰框 停用）· 蓝框 待提交 · 黄框 拖动中",
    ))
    .push(roi::preview(
        Some(image),
        committed,
        pending,
        editable,
        drag,
    ))
    .into()
}
