//! Shared GUI contracts for operator-specific stage editors.

use super::*;
use crate::application::editing::{ColorEditorValues, EditRequest, OperatorEditorCapability};
use crate::domain::id::OperatorId;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct OperatorChoice {
    pub(super) operator_id: OperatorId,
    pub(super) display_name: String,
}

impl std::fmt::Display for OperatorChoice {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.display_name)
    }
}

pub(super) fn choices(
    catalog: &crate::application::editing::OperatorEditorCatalog,
) -> Vec<OperatorChoice> {
    catalog
        .entries()
        .map(|entry| OperatorChoice {
            operator_id: entry.operator_id.clone(),
            display_name: entry.display_name.clone(),
        })
        .collect()
}

pub(super) fn supports_new_stage(
    catalog: &OperatorEditorCatalog,
    operator_id: &OperatorId,
) -> bool {
    OperatorEditorKind::from_catalog(catalog, operator_id).is_some()
}

pub(super) fn supports_authoring(
    shell: &Shell,
    stage_id: Option<&StageId>,
    capability: crate::application::editing::OperatorAuthoringCapability,
) -> bool {
    let Some(runtime) = &shell.started else {
        return false;
    };
    let operator_id = if let Some(stage_id) = stage_id {
        let Screen::Edit(screen) = &runtime.snapshot.screen else {
            return false;
        };
        edit::stages(&screen.draft, shell.edit_channel.as_ref())
            .iter()
            .find(|stage| &stage.stage_id == stage_id)
            .map(|stage| &stage.operator_id)
    } else {
        shell.selected_new_operator.as_ref()
    };
    operator_id
        .and_then(|id| runtime._editor_catalog.entry(id))
        .is_some_and(|entry| entry.authoring_capability == Some(capability))
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum OperatorEditorKind {
    ColorMeanMatch,
    ShapeTemplateMatch,
}

impl OperatorEditorKind {
    pub(super) fn from_catalog(
        catalog: &OperatorEditorCatalog,
        operator_id: &OperatorId,
    ) -> Option<Self> {
        match catalog.entry(operator_id)?.editor_capability? {
            OperatorEditorCapability::ColorMeanMatch => Some(Self::ColorMeanMatch),
            OperatorEditorCapability::ShapeTemplateMatch => Some(Self::ShapeTemplateMatch),
        }
    }

    pub(super) const fn default_display_name(self) -> &'static str {
        match self {
            Self::ColorMeanMatch => "颜色阶段",
            Self::ShapeTemplateMatch => "轮廓阶段",
        }
    }
}

pub(super) fn insert_color_request(
    channel_id: ChannelId,
    draft: &crate::app_controller::snapshot::DraftConfigSnapshot,
    operator_id: OperatorId,
    display_name: String,
    values: ColorEditorValues,
) -> Result<EditRequest, &'static str> {
    if display_name.trim().is_empty() {
        return Err("阶段显示名称不能为空");
    }
    Ok(EditRequest::InsertColor {
        channel_id,
        stage_id: generate_stage_id_for(draft, operator_id.as_str()),
        operator_id,
        display_name,
        before_stage_id: None,
        values,
    })
}

pub(super) fn generate_stage_id_for(
    draft: &crate::app_controller::snapshot::DraftConfigSnapshot,
    operator_id: &str,
) -> StageId {
    let existing = draft
        .channels
        .iter()
        .flat_map(|channel| &channel.stages)
        .map(|stage| stage.stage_id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if !existing.contains(operator_id) {
        return StageId::new(operator_id).expect("built-in operator id is a valid stage id");
    }
    for suffix in 2_u64.. {
        let candidate = format!("{operator_id}_{suffix}");
        if !existing.contains(candidate.as_str()) {
            return StageId::new(candidate).expect("generated stage id is valid");
        }
    }
    unreachable!("u64 iteration is unbounded for practical draft sizes")
}

pub(super) fn editor_locked(shell: &Shell) -> bool {
    shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.color_extraction.is_busy()
        || shell.shape_authoring.is_busy()
}

pub(super) fn candidate_actions<'a>(
    label: &'static str,
    apply: Message,
    cancel: Message,
    enabled: bool,
) -> Element<'a, Message> {
    iced::widget::row![
        style::action(
            "查看候选",
            Some(Message::Workspace(workspace::Action::ViewCandidate(true)))
        ),
        style::primary_action(label, enabled.then_some(apply)),
        style::action("取消候选", enabled.then_some(cancel)),
    ]
    .spacing(6)
    .wrap()
    .into()
}

pub(super) fn labeled_input<'a, F>(
    label: &'a str,
    value: &'a str,
    on_input: F,
    disabled: bool,
) -> Element<'a, Message>
where
    F: Fn(String) -> Message + 'a,
{
    let input = if disabled {
        text_input("", value).style(style::disabled_input_style)
    } else {
        text_input("", value).on_input(on_input)
    };
    iced::widget::column![style::muted(format!("{label}：")), input]
        .spacing(2)
        .width(Length::Fill)
        .into()
}

pub(super) fn region<'a>(
    shell: &Shell,
    title: &str,
    fields: [Element<'a, Message>; 4],
) -> Element<'a, Message> {
    use iced::widget::row;
    let [x, y, w, h] = fields;
    stage_panel::Section::Region.view(
        shell,
        title,
        "图像宽高比例",
        row![
            row![x, y].spacing(4).width(182),
            row![w, h].spacing(4).width(182)
        ]
        .spacing(6)
        .wrap(),
    )
}

pub(super) struct ToleranceControls<'a> {
    pub mode: tolerance::ToleranceEditMode,
    pub state: tolerance::TolerancePercentState,
    pub input: &'a tolerance::TolerancePercentInput,
}
impl<'a> ToleranceControls<'a> {
    pub fn view(
        self,
        shell: &Shell,
        mode: impl Fn(tolerance::ToleranceEditMode) -> Message,
        percent: impl Fn(u8) -> Message + 'a,
        edit: impl Fn(String) -> Message + 'a,
        details: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        use iced::widget::{column, row, slider};
        use tolerance::{ToleranceEditMode::*, TolerancePercentState::*};
        let enabled = !editor_locked(shell);
        let switch = row![
            style::choice_action(
                "简化",
                enabled.then(|| mode(Simplified)),
                self.mode == Simplified
            ),
            style::choice_action(
                "详细",
                enabled.then(|| mode(Detailed)),
                self.mode == Detailed
            )
        ]
        .spacing(6);
        let summary = self.state.summary(self.input);
        let mut body = column![switch].spacing(4);
        if self.mode == Detailed {
            body = body.push(details);
        } else {
            let mut line = row![style::body("容错度")]
                .spacing(6)
                .align_y(iced::Alignment::Center);
            if let Mapped(p) = self.state
                && enabled
            {
                line = line.push(slider(0..=100, p, percent));
            }
            body = body.push(
                line.push(
                    text_input("0–100", &self.input.text)
                        .width(86)
                        .on_input_maybe(enabled.then_some(edit)),
                )
                .push(style::body("%")),
            );
        }
        stage_panel::Section::Tolerance.view(
            shell,
            "匹配容差",
            summary,
            body.push(self.input.error.map(style::error)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheme::{OperatorEditorCatalog, OperatorEditorEntry};

    fn operator_id(value: &str) -> OperatorId {
        OperatorId::new(value).unwrap()
    }

    #[test]
    fn catalog_choices_preserve_injected_order_display_names_and_typed_ids() {
        let catalog = OperatorEditorCatalog::from_entries_for_test(vec![
            OperatorEditorEntry {
                operator_id: operator_id("shape_template_match"),
                display_name: "先显示轮廓".into(),
                editor_capability: None,
                authoring_capability: None,
                decision_fields: vec![],
            },
            OperatorEditorEntry {
                operator_id: operator_id("future_operator"),
                display_name: "未来算子".into(),
                editor_capability: None,
                authoring_capability: None,
                decision_fields: vec![],
            },
        ]);
        let values = choices(&catalog);
        assert_eq!(values[0].display_name, "先显示轮廓");
        assert_eq!(values[0].operator_id, operator_id("shape_template_match"));
        assert_eq!(values[1].display_name, "未来算子");
        assert_eq!(values[1].operator_id, operator_id("future_operator"));
    }

    #[test]
    fn only_specialized_new_stage_operators_are_enabled() {
        let catalog = OperatorEditorCatalog::from_registry(
            &crate::scheme::OperatorRegistry::formal(std::time::Duration::from_secs(1)),
        );
        assert!(supports_new_stage(
            &catalog,
            &operator_id("color_mean_match")
        ));
        assert!(supports_new_stage(
            &catalog,
            &operator_id("shape_template_match")
        ));
        assert!(!supports_new_stage(
            &catalog,
            &operator_id("future_operator")
        ));
        assert!(Shell::default().selected_new_operator.is_none());
    }

    #[test]
    fn dispatch_without_injected_catalog_is_inert_and_preserves_form_defaults() {
        let mut color = Shell {
            edit_channel: Some(ChannelId::new("main").unwrap()),
            selected_new_operator: Some(operator_id("color_mean_match")),
            ..Shell::default()
        };
        assert_eq!(
            update::update(&mut color, Message::AddSelectedOperator).units(),
            0
        );
        assert_eq!(
            color.insert_form.tolerance_percent_state,
            crate::gui::tolerance::TolerancePercentState::Mapped(50)
        );
        assert_eq!(color.new_stage_editor, None);
        assert!(color.modify_observation.is_none());

        let mut unknown = Shell {
            edit_channel: Some(ChannelId::new("main").unwrap()),
            selected_new_operator: Some(operator_id("future_operator")),
            ..Shell::default()
        };
        assert_eq!(
            update::update(&mut unknown, Message::AddSelectedOperator).units(),
            0
        );
        assert_eq!(
            unknown.notice.as_deref(),
            Some("当前版本不支持该算子的新增表单")
        );
        assert!(unknown.new_stage_editor.is_none());
        assert!(unknown.modify_observation.is_none());
    }

    #[test]
    fn injected_capability_selects_form_without_interpreting_operator_spelling() {
        let catalog = OperatorEditorCatalog::from_entries_for_test(vec![
            OperatorEditorEntry {
                operator_id: operator_id("renamed_operator"),
                display_name: "颜色表单".into(),
                editor_capability: Some(OperatorEditorCapability::ColorMeanMatch),
                authoring_capability: None,
                decision_fields: vec![],
            },
            OperatorEditorEntry {
                operator_id: operator_id("color_mean_match"),
                display_name: "未注册表单".into(),
                editor_capability: None,
                authoring_capability: None,
                decision_fields: vec![],
            },
        ]);
        assert_eq!(choices(&catalog).len(), 2);
        assert_eq!(
            OperatorEditorKind::from_catalog(&catalog, &operator_id("renamed_operator")),
            Some(OperatorEditorKind::ColorMeanMatch)
        );
        assert!(!supports_new_stage(
            &catalog,
            &operator_id("color_mean_match")
        ));
    }
}
