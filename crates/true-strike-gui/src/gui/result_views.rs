use super::*;

mod categories;
mod stages;

use crate::app_controller::snapshot::{AcceptedInspectionStatus, DraftContentId, InspectionSource};
use crate::application::authoring::AuthoringToken;
use crate::domain::id::{InspectionId, StageId};
use crate::inspection::result::{ChannelOutput, InspectionError, ScopeResult};
use iced::widget::{column, container, row, scrollable};
use iced::{Background, Border, Color};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ResultTone {
    Local,
    Pass,
    Fail,
    Failed,
}

impl ResultTone {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Local => "单路完成",
            Self::Pass => "整件合格",
            Self::Fail => "整件不合格",
            Self::Failed => "执行失败 · 无整件结论",
        }
    }

    /// Color of the result mark: banner text, and banner border.
    pub(super) const fn mark(self) -> Color {
        match self {
            Self::Local => Color::from_rgb8(29, 78, 119),
            Self::Pass => style::SUCCESS,
            Self::Fail => style::DANGER,
            Self::Failed => style::WARNING,
        }
    }

    /// Tinted background of the result banner inside a panel.
    pub(super) const fn surface(self) -> Color {
        match self {
            Self::Local => style::SURFACE,
            Self::Pass => style::SUCCESS_SURFACE,
            Self::Fail => style::DANGER_SURFACE,
            Self::Failed => style::WARNING_SURFACE,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Category {
    #[default]
    Test,
    Extraction,
    Issues,
    Reference,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Select(Category),
    Stage(InspectionId, ChannelId, StageId),
    Details(Category),
}

#[derive(Default)]
pub(super) struct Feedback {
    pub category: Category,
    unread: [bool; 4],
    details: [bool; 4],
    expanded: Option<(InspectionId, ChannelId, StageId)>,
    accepted: Option<(InspectionId, AcceptedInspectionStatus)>,
    result: Option<InspectionId>,
    content: Option<DraftContentId>,
    candidate: Option<AuthoringToken>,
    validation_detail: String,
    timeout: bool,
    interrupted: Vec<ChannelId>,
    acquisition: Option<String>,
}

impl Feedback {
    pub(super) fn handle(&mut self, action: Action) {
        match action {
            Action::Select(category) => {
                self.category = category;
                self.unread[category as usize] = false;
            }
            Action::Stage(id, channel, stage) => {
                let key = (id, channel, stage);
                self.expanded = (self.expanded.as_ref() != Some(&key)).then_some(key);
            }
            Action::Details(category) => {
                let open = &mut self.details[category as usize];
                *open = !*open;
            }
        }
    }

    fn changed(&mut self, category: Category) {
        self.unread[category as usize] = self.category != category;
    }

    pub(super) fn request_changed(&mut self) {
        self.changed(Category::Test);
        self.acquisition = None;
    }

    pub(super) fn validation_problem(&mut self, location: &crate::scheme::ConfigLocation) {
        self.validation_detail = categories::validation_detail(location);
        self.changed(Category::Issues);
    }

    pub(super) fn unread(&self, category: Category) -> bool {
        self.unread[category as usize]
    }

    pub(super) fn acquisition_problem(&mut self, reason: String) {
        self.acquisition = Some(reason);
        self.changed(Category::Issues);
    }

    fn has_issues(&self, error: Option<&EditError>, edit: &EditScreenSnapshot) -> bool {
        error.is_some()
            || self.acquisition.is_some()
            || !self.interrupted.is_empty()
            || self.timeout
            || edit
                .presentation
                .as_ref()
                .is_some_and(|p| result_tone(p) == ResultTone::Failed)
    }
}

// Only track identities. Never replace the scrollable, move focus or open a panel on delivery.
pub(super) fn observe(shell: &mut Shell) {
    let Some(runtime) = &shell.started else {
        return;
    };
    let Screen::Edit(edit) = &runtime.snapshot.screen else {
        return;
    };
    if shell.edit_session_id != Some(edit.mode_session_id)
        || shell.shutdown != GuiShutdownState::Running
    {
        return;
    }
    let state = &mut shell.feedback;
    let accepted = edit
        .latest_accepted
        .as_ref()
        .map(|a| (a.metadata.inspection_id(), a.status));
    let result = edit
        .presentation
        .as_ref()
        .map(|p| p.metadata().inspection_id());
    if state.accepted != accepted || state.result != result {
        state.changed(Category::Test);
        if state.result != result {
            state.expanded = None;
            if edit
                .presentation
                .as_ref()
                .is_some_and(|p| result_tone(p) == ResultTone::Failed)
            {
                state.changed(Category::Issues);
            }
        }
        state.accepted = accepted;
        state.result = result;
    }
    // The terminal snapshot can arrive before the reliable acceptance reply.
    let timeout = shell
        .inspection_request
        .as_ref()
        .is_some_and(|r| r.timed_out(edit.latest_accepted.as_ref()));
    if timeout && !state.timeout {
        state.changed(Category::Issues);
    }
    state.timeout = timeout;
    if state
        .content
        .replace(edit.draft.draft_content_id)
        .is_some_and(|id| id != edit.draft.draft_content_id)
    {
        state.changed(Category::Reference);
        if result.is_some() {
            state.changed(Category::Test);
        }
    }
    let token = shell
        .color_extraction
        .candidate()
        .map(|c| c.token())
        .or_else(|| shell.shape_authoring.candidate().map(|c| c.token()));
    if state.candidate.as_ref() != token {
        state.candidate = token.cloned();
        state.unread[Category::Extraction as usize] =
            token.is_some() && state.category != Category::Extraction;
    }
    let interrupted: Vec<_> = edit
        .draft
        .channels
        .iter()
        .filter(|c| {
            use crate::camera::message::CameraStopReason::CaptureInterrupted;
            matches!(
                runtime
                    .snapshot
                    .camera_status
                    .get(&c.channel_id)
                    .map(|s| s.actor),
                Some(
                    CameraActorProjection::Stopping(CaptureInterrupted)
                        | CameraActorProjection::Stopped(CaptureInterrupted)
                )
            )
        })
        .map(|c| c.channel_id.clone())
        .collect();
    if interrupted != state.interrupted {
        if !interrupted.is_empty() {
            state.changed(Category::Issues);
        }
        state.interrupted = interrupted;
    }
    if !state.has_issues(shell.edit_error.as_ref(), edit) {
        state.unread[Category::Issues as usize] = false;
    }
}

pub(super) fn attention(shell: &Shell, edit: &EditScreenSnapshot) -> bool {
    shell.edit_error.is_some()
        || !shell.feedback.interrupted.is_empty()
        || shell.feedback.unread.contains(&true)
        || shell
            .inspection_request
            .as_ref()
            .is_some_and(|r| r.abnormal(edit.latest_accepted.as_ref()))
}

pub(super) fn feedback_view<'a>(
    shell: &'a Shell,
    edit: &'a EditScreenSnapshot,
) -> Element<'a, Message> {
    use Category::*;
    let state = &shell.feedback;
    let mut tabs = row![].spacing(4);
    for (category, label) in [
        (Test, "测试"),
        (Extraction, "提取"),
        (Issues, "问题"),
        (Reference, "参考"),
    ] {
        let badge = if state.unread(category) {
            " •"
        } else {
            " \u{2002}"
        };
        tabs = tabs.push(style::choice_action(
            format!("{label}{badge}"),
            Some(Message::Feedback(Action::Select(category))),
            state.category == category,
        ));
    }
    let body = match state.category {
        Test => presentation_view(shell),
        Extraction => categories::extraction(shell, edit),
        Issues => categories::issues(shell, edit),
        Reference => categories::reference(shell, edit),
    };
    column![
        tabs.wrap(),
        scrollable(body).width(Length::Fill).height(Length::Fill)
    ]
    .spacing(8)
    .into()
}

pub(super) fn result_tone(presentation: &InspectionPresentation) -> ResultTone {
    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => match output.scope_result {
            ScopeResult::ChannelTest => ResultTone::Local,
            ScopeResult::Workpiece(InspectionDecision::Pass) => ResultTone::Pass,
            ScopeResult::Workpiece(InspectionDecision::Fail) => ResultTone::Fail,
        },
        InspectionPresentationOutcome::Failed(_) => ResultTone::Failed,
    }
}

pub(super) fn channel_output<'a>(
    presentation: &'a InspectionPresentation,
    channel: &ChannelId,
) -> Option<&'a ChannelOutput> {
    match presentation.outcome() {
        InspectionPresentationOutcome::Completed(output) => output
            .channels
            .iter()
            .find(|output| &output.channel_id == channel),
        InspectionPresentationOutcome::Failed(_) => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Provenance {
    Current,
    Previous,
    Modified,
}

impl Provenance {
    fn new(
        source: Option<DraftContentId>,
        draft: Option<DraftContentId>,
        owns_result: bool,
    ) -> Self {
        if source != draft {
            Self::Modified
        } else if owns_result {
            Self::Current
        } else {
            Self::Previous
        }
    }
}

pub(super) fn presentation_view(shell: &Shell) -> Element<'_, Message> {
    let snapshot = &shell.started.as_ref().expect("mode screen").snapshot;
    let screen = &snapshot.screen;
    let (latest, source, draft) = match screen {
        Screen::Edit(edit) => (
            edit.latest_accepted.as_ref(),
            edit.presentation_source.as_ref(),
            Some(edit.draft.draft_content_id),
        ),
        Screen::Production(production) => (
            production.latest_accepted.as_ref(),
            production.presentation_source.as_ref(),
            None,
        ),
        _ => unreachable!(),
    };
    let request = shell.inspection_request.as_ref();
    let mut result = column![].spacing(8);
    let presentation = frames::presentation(screen);
    let owns_result = request
        .zip(presentation)
        .is_some_and(|(r, p)| r.owns_result(latest, p.metadata()));
    if let Some(request) = request
        && !owns_result
    {
        result = result.push(style::body(
            request.summary_with_activity(latest, &snapshot.inspection_status),
        ));
    }
    let (Some(p), Some(source)) = (presentation, source) else {
        return result.push(style::muted("暂无可用结果")).into();
    };
    let metadata = p.metadata();
    let provenance = Provenance::new(source.draft_content_id, draft, owns_result);
    let current = provenance == Provenance::Current;
    let inspection = metadata.inspection_id();
    let scope = match (metadata.inspection_kind(), metadata.scope()) {
        (InspectionKind::Production, _) => "生产检查",
        (_, InspectionScope::Workpiece) => "整件测试",
        (_, InspectionScope::Channel(_)) => "单路测试",
    };
    let prefix = if current {
        "本次结果"
    } else {
        "上次结果"
    };
    result = result.push(style::body(format!(
        "{prefix} · {scope} #{} · 修订 {}",
        inspection.get(),
        metadata.scheme_revision()
    )));
    if provenance == Provenance::Modified {
        result = result.push(style::body("草稿已修改，需重测"));
    }
    let tone = result_tone(p);
    let label = match (tone, metadata.scope()) {
        (ResultTone::Local, InspectionScope::Channel(id)) => {
            format!("单路完成 · {}", channel_name(source, id))
        }
        _ => tone.label().to_owned(),
    };
    result = result.push(if current {
        result_banner(tone, label)
    } else {
        style::muted(label).into()
    });
    if let InspectionPresentationOutcome::Failed(error) = p.outcome() {
        result = result.push(style::muted(failure(p, source, error)));
    }
    let production = matches!(screen, Screen::Production(_));
    let image = shell
        .presentation
        .as_ref()
        .filter(|i| i.inspection == inspection);
    for summary in &source.channels {
        let id = &summary.channel_id;
        let Some(frame) = p.frame_set().get(id) else {
            continue;
        };
        let output = channel_output(p, id);
        let name = channel_name(source, id);
        let title = format!("{name} · 固定帧 #{}", frame.frame_id().get());
        if production {
            let selected = image.filter(|i| &i.channel == id);
            result = result.push(style::choice_action(
                title,
                Some(Message::SelectResult(inspection, id.clone())),
                selected.is_some(),
            ));
            let Some(image) = selected else { continue };
            result = result.push(
                container(roi::inspection_preview(frame, output, image.handle.clone())).height(260),
            );
        } else {
            result = result.push(
                row![
                    style::section_title(title),
                    style::compact_action(
                        "查看图像",
                        Some(Message::Workspace(workspace::Action::ViewTest(
                            inspection,
                            id.clone()
                        )))
                    )
                ]
                .spacing(6)
                .wrap(),
            );
        }
        if let Some(output) = output {
            result = result.push(stages::view(&shell.feedback, p, output));
        } else if tone != ResultTone::Failed {
            result = result.push(style::muted("无阶段输出"));
        }
    }
    result.into()
}

fn channel_name(source: &InspectionSource, id: &ChannelId) -> String {
    let Some(channel) = source.channels.iter().find(|c| &c.channel_id == id) else {
        return id.as_str().into();
    };
    if source
        .channels
        .iter()
        .any(|c| &c.channel_id != id && c.display_name == channel.display_name)
    {
        format!("{} ({})", channel.display_name, id.as_str())
    } else {
        channel.display_name.clone()
    }
}

fn failure(
    p: &InspectionPresentation,
    source: &InspectionSource,
    error: &InspectionError,
) -> String {
    let object = match error {
        InspectionError::OperatorExecutionFailed {
            channel_id,
            stage_id,
            ..
        } => {
            let stage = p
                .stage_identities()
                .iter()
                .find(|s| s.channel_id() == channel_id && s.stage_id() == stage_id)
                .map_or_else(
                    || stage_id.as_str().to_owned(),
                    |s| format!("{} ({})", s.display_name(), stage_id.as_str()),
                );
            format!("{} › {stage}", channel_name(source, channel_id))
        }
        InspectionError::DecisionEvaluationFailed { .. } => "整件判定".into(),
    };
    let (summary, code) = inspection_error_display(error);
    format!("{object} · {summary} · 错误码：{code}")
}

fn result_banner(tone: ResultTone, label: String) -> Element<'static, Message> {
    container(text(label).size(22))
        .padding([12, 18])
        .width(Length::Fill)
        .center_x(Length::Fill)
        .style(move |_| container::Style {
            text_color: Some(tone.mark()),
            background: Some(Background::Color(tone.surface())),
            border: Border {
                color: tone.mark(),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

pub(super) fn stage_label(
    presentation: &InspectionPresentation,
    channel: &ChannelId,
    stage_id: &StageId,
) -> String {
    let identity = presentation
        .stage_identities()
        .iter()
        .find(|identity| identity.channel_id() == channel && identity.stage_id() == stage_id)
        .expect("presentation stage output is missing its pinned stage identity");
    format!("{} ({})", identity.display_name(), stage_id.as_str())
}

pub(super) fn inspection_error_display(error: &InspectionError) -> (&'static str, &str) {
    match error {
        InspectionError::OperatorExecutionFailed { code, .. } => {
            ("阶段算子执行失败，请检查阶段参数后重试", code)
        }
        InspectionError::DecisionEvaluationFailed { code, .. } => {
            ("判定规则执行失败，请检查判定规则后重试", code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_owned_results_with_matching_content_get_a_current_banner() {
        let content = Some(DraftContentId::default());
        // The controller keeps this opaque identity on save, independently of revision.
        assert_eq!(Provenance::new(content, content, true), Provenance::Current);
        assert_eq!(
            Provenance::new(content, content, false),
            Provenance::Previous
        );
        assert_eq!(Provenance::new(None, content, true), Provenance::Modified);
        assert_eq!(Provenance::new(None, None, true), Provenance::Current);
    }

    #[test]
    fn duplicate_pinned_channel_names_are_disambiguated_locally() {
        use crate::app_controller::message::ChannelSummary;
        let mut source = InspectionSource {
            channels: ["left", "right"]
                .map(|id| ChannelSummary {
                    channel_id: ChannelId::new(id).unwrap(),
                    display_name: "端部".into(),
                })
                .into(),
            draft_content_id: None,
        };
        let right = &ChannelId::new("right").unwrap();
        assert_eq!(channel_name(&source, right), "端部 (right)");
        source.channels.remove(0);
        assert_eq!(channel_name(&source, right), "端部");
    }
}
