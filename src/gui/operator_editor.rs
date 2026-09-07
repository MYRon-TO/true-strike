//! Shared GUI contracts for operator-specific stage editors.

use super::*;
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

pub(super) fn choices(catalog: &crate::scheme::OperatorEditorCatalog) -> Vec<OperatorChoice> {
    catalog
        .entries()
        .map(|entry| OperatorChoice {
            operator_id: entry.operator_id.clone(),
            display_name: entry.display_name.clone(),
        })
        .collect()
}

pub(super) fn supports_new_stage(operator_id: &OperatorId) -> bool {
    OperatorEditorKind::from_operator_id(operator_id.as_str()).is_some()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum OperatorEditorKind {
    ColorMeanMatch,
    ShapeTemplateMatch,
}

impl OperatorEditorKind {
    pub(super) fn from_operator_id(operator_id: &str) -> Option<Self> {
        match operator_id {
            form::COLOR_MEAN_MATCH_OPERATOR_ID => Some(Self::ColorMeanMatch),
            shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID => Some(Self::ShapeTemplateMatch),
            _ => None,
        }
    }

    pub(super) const fn operator_id(self) -> &'static str {
        match self {
            Self::ColorMeanMatch => form::COLOR_MEAN_MATCH_OPERATOR_ID,
            Self::ShapeTemplateMatch => shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID,
        }
    }

    pub(super) const fn default_display_name(self) -> &'static str {
        match self {
            Self::ColorMeanMatch => "颜色阶段",
            Self::ShapeTemplateMatch => "轮廓阶段",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct StageInsertRequest {
    pub(super) kind: OperatorEditorKind,
    pub(super) display_name: String,
    pub(super) parameters: crate::scheme::ParameterValue,
    pub(super) before_stage_id: Option<StageId>,
}

pub(super) fn insert_stage_mutation(
    draft: &crate::app_controller::snapshot::DraftConfigSnapshot,
    request: StageInsertRequest,
) -> Result<DraftMutation, &'static str> {
    if request.display_name.trim().is_empty() {
        return Err("阶段显示名称不能为空");
    }
    let operator_id = request.kind.operator_id();
    Ok(DraftMutation::InsertStage {
        before_stage_id: request.before_stage_id,
        stage: crate::scheme::StageConfig {
            stage_id: generate_stage_id_for(draft, operator_id),
            display_name: request.display_name,
            operator_id: crate::domain::id::OperatorId::new(operator_id)
                .expect("built-in operator id is valid"),
            enabled: true,
            parameters: request.parameters,
        },
    })
}

pub(super) fn generate_stage_id_for(
    draft: &crate::app_controller::snapshot::DraftConfigSnapshot,
    operator_id: &str,
) -> StageId {
    let existing = draft
        .stages
        .iter()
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
    apply: Message,
    cancel: Message,
    enabled: bool,
) -> Element<'a, Message> {
    iced::widget::row![
        button("应用候选").on_press_maybe(enabled.then_some(apply)),
        button("取消候选").on_press_maybe(enabled.then_some(cancel)),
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
    let input = text_input("", value);
    let input = if disabled {
        input
    } else {
        input.on_input(on_input)
    };
    iced::widget::row![text(format!("{label}：")), input]
        .spacing(4)
        .wrap()
        .into()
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
        assert!(supports_new_stage(&operator_id("color_mean_match")));
        assert!(supports_new_stage(&operator_id("shape_template_match")));
        assert!(!supports_new_stage(&operator_id("future_operator")));
        assert!(Shell::default().selected_new_operator.is_none());
    }

    #[test]
    fn unified_color_dispatch_uses_fifty_percent_and_unknown_dispatch_is_inert() {
        let mut color = Shell {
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
        assert_eq!(
            color.new_stage_editor,
            Some(OperatorEditorKind::ColorMeanMatch)
        );
        assert!(color.modify_observation.is_none());

        let mut unknown = Shell {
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
}
