//! Keep the current request outside both scrollable work areas. A stopped
//! camera affects acquisition, never the verdict for an already pinned set.
use super::*;
use crate::app_controller::snapshot::ProductionScreenSnapshot;
use iced::widget::column;
use style::results::{Current, Verdict, results};

pub(in crate::gui) fn production(
    shell: &Shell,
    screen: &ProductionScreenSnapshot,
) -> (Element<'static, Message>, Element<'static, Message>) {
    let latest = screen.latest_accepted.as_ref();
    let request = shell.inspection_request.as_ref();
    let presentation = screen.presentation.as_deref();
    let owned =
        presentation.filter(|p| request.is_some_and(|r| r.owns_result(latest, p.metadata())));
    let current = if let Some(p) = owned {
        let verdict = match result_tone(p) {
            ResultTone::Pass => Verdict::Pass,
            ResultTone::Fail => Verdict::Fail,
            ResultTone::Failed => Verdict::NoVerdict("执行失败"),
            ResultTone::Local => unreachable!("production only checks whole workpieces"),
        };
        results(
            "本次整件检查",
            Some(p.metadata().inspection_id().get()),
            Current::Whole(verdict),
            None,
        )
    } else if let Some(request) = request {
        let activity = &shell.started.as_ref().unwrap().snapshot.inspection_status;
        let summary = request.summary_with_activity(latest, activity);
        if request.abnormal(latest) {
            results(
                "生产检查",
                None,
                Current::Whole(Verdict::NoVerdict(&summary)),
                None,
            )
        } else {
            style::section_title(summary).into()
        }
    } else {
        style::section_title("尚未检查 · 请核对实时画面").into()
    };
    let (Some(p), Some(source)) = (presentation, screen.presentation_source.as_ref()) else {
        return (current, style::muted("暂无可用结果").into());
    };
    let inspection = p.metadata().inspection_id();
    let image = shell
        .presentation
        .as_ref()
        .filter(|i| i.inspection == inspection);
    let mut title = if owned.is_some() {
        format!("本次结果 #{}", inspection.get())
    } else {
        format!(
            "上次结果 · 整件检查 #{} · {}",
            inspection.get(),
            result_tone(p).label()
        )
    };
    let mut choices = row![].spacing(4);
    for channel in &source.channels {
        let id = &channel.channel_id;
        if p.frame_set().get(id).is_some() {
            choices = choices.push(style::choice_action(
                channel_name(source, id),
                Some(Message::SelectResult(inspection, id.clone())),
                image.is_some_and(|i| &i.channel == id),
            ));
        }
    }
    let mut details = column![choices.wrap()].spacing(8).width(Length::Fill);
    if let InspectionPresentationOutcome::Failed(error) = p.outcome() {
        details = details.push(style::body(failure(p, source, error)));
    }
    if let Some(image) = image
        && let Some(frame) = p.frame_set().get(&image.channel)
    {
        let name = channel_name(source, &image.channel);
        title.push_str(&format!(" · {name} · 固定帧 #{}", frame.frame_id().get()));
        let output = channel_output(p, &image.channel);
        details = details.push(
            container(roi::inspection_preview(frame, output, image.handle.clone()))
                .width(Length::Fill)
                .height(240),
        );
        if let Some(output) = output {
            details = details.push(stages::view(&shell.feedback, p, output));
        }
    } else {
        details = details.push(style::muted("请选择通道复核固定帧"));
    }
    let review = column![
        style::body(title),
        scrollable(details).width(Length::Fill).height(Length::Fill)
    ]
    .spacing(8);
    (current, review.into())
}
