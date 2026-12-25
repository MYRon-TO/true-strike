//! Typed StageOutputRef selection coordination for the expression editor.

use super::*;
use crate::domain::id::{DecisionFieldId, StageId};
use crate::gui::expression::StageOutputRefForm;
use crate::gui::reference_candidates::{
    ReferenceCandidate, channel_groups, reference_candidate_for_ids,
    reference_candidates_for_expression, reference_channel, stage_groups,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ExpressionFieldSelectionError {
    StageUnselected,
    CandidateNotAvailable,
}

impl std::fmt::Display for ExpressionFieldSelectionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::StageUnselected => "必须先选择阶段",
            Self::CandidateNotAvailable => "字段不属于当前阶段或不符合当前表达式类型约束",
        })
    }
}

/// Applies a typed field choice only when the filtered candidates contain the exact pair.
///
/// The display label is deliberately not part of this operation. Validation happens before the
/// form is mutated, so rejected choices preserve the existing field selection.
pub(super) fn select_field_from_candidates(
    reference: &mut StageOutputRefForm,
    field_id: DecisionFieldId,
    candidates: &[ReferenceCandidate],
) -> Result<(), ExpressionFieldSelectionError> {
    let Some(stage_id) = reference.stage_id.as_ref() else {
        return Err(ExpressionFieldSelectionError::StageUnselected);
    };
    if reference_candidate_for_ids(candidates, stage_id, &field_id).is_none() {
        return Err(ExpressionFieldSelectionError::CandidateNotAvailable);
    }
    reference.select_field(field_id);
    Ok(())
}

pub(super) enum Selection {
    NewReference,
    Channel(ChannelId),
    Stage(StageId),
    Field(StageId, DecisionFieldId),
}

fn only<T>(mut groups: impl Iterator<Item = T>) -> Option<T> {
    let first = groups.next()?;
    groups.next().is_none().then_some(first)
}

fn choose_stage(reference: &mut StageOutputRefForm, fields: &[ReferenceCandidate]) {
    reference.select_stage(fields[0].stage_id.clone());
    reference.field_id = reference
        .field_id
        .take()
        .filter(|id| fields.iter().any(|field| field.field_id == *id));
    if let [field] = fields {
        reference.select_field(field.field_id.clone());
    }
}

fn choose_channel(reference: &mut StageOutputRefForm, channel: &[ReferenceCandidate]) {
    *reference = StageOutputRefForm {
        pending_channel_id: Some(channel[0].channel_id.clone()),
        ..Default::default()
    };
    if let Some(fields) = only(stage_groups(channel)) {
        choose_stage(reference, fields);
    }
}

/// Called only on node creation or explicit input, never on snapshot refresh.
pub(super) fn select(shell: &mut Shell, selection: Selection) -> Result<(), String> {
    let runtime = shell.started.as_ref().ok_or("应用尚未启动")?;
    let Screen::Edit(screen) = &runtime.snapshot.screen else {
        return Err("当前不在编辑模式".into());
    };
    let form = shell.edit_form.as_mut().ok_or("当前不在编辑模式")?;
    let DecisionRuleForm::Expression(root) = &mut form.decision_rule else {
        return Err("当前判定规则没有可编辑表达式".into());
    };
    let path = &shell.selected_expression_path;
    let candidates =
        reference_candidates_for_expression(&screen.draft, &runtime._editor_catalog, root, path)
            .map_err(|error| format!("{error:?}"))?;
    let Some(ExpressionNodeForm::StageOutputRef { reference }) = root.node_mut(path) else {
        return Err("选中的节点不是阶段输出引用".into());
    };
    let current = reference_channel(&screen.draft, reference);
    match selection {
        Selection::NewReference => {
            if let Some(channel) = only(channel_groups(&candidates)) {
                choose_channel(reference, channel);
            }
        }
        Selection::Channel(id) => {
            let channel = channel_groups(&candidates)
                .find(|group| group[0].channel_id == id)
                .ok_or("通道没有兼容阶段")?;
            if let Some(fields) = stage_groups(channel)
                .find(|group| Some(&group[0].stage_id) == reference.stage_id.as_ref())
            {
                choose_stage(reference, fields);
            } else {
                choose_channel(reference, channel);
            }
        }
        Selection::Stage(id) => {
            let fields = channel_groups(&candidates)
                .find(|group| Some(&group[0].channel_id) == current)
                .and_then(|channel| stage_groups(channel).find(|group| group[0].stage_id == id))
                .ok_or("阶段不属于当前通道或没有兼容字段")?;
            choose_stage(reference, fields);
        }
        Selection::Field(stage, field) => {
            if reference.stage_id.as_ref() != Some(&stage) {
                return Err(ExpressionFieldSelectionError::CandidateNotAvailable.to_string());
            }
            select_field_from_candidates(reference, field, &candidates)
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "expression_selection_tests.rs"]
mod tests;
