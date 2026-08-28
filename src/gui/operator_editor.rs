//! Shared GUI contracts for operator-specific stage editors.

use super::*;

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
    let input = text_input("请输入", value);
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
