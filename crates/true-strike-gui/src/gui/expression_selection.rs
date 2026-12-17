//! Typed StageOutputRef selection coordination for the expression editor.

use super::*;
use crate::domain::id::{DecisionFieldId, StageId};
use crate::gui::expression::StageOutputRefForm;
use crate::gui::reference_candidates::{
    ReferenceCandidate, reference_candidate_for_ids, reference_candidates_for_expression,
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

pub(super) fn select_stage(shell: &mut Shell, stage_id: StageId) -> bool {
    let candidates = {
        let Some(runtime) = shell.started.as_ref() else {
            return false;
        };
        let Some(form) = shell.edit_form.as_ref() else {
            return false;
        };
        let DecisionRuleForm::Expression(root) = &form.decision_rule else {
            return false;
        };
        let Screen::Edit(screen) = &runtime.snapshot.screen else {
            return false;
        };
        reference_candidates_for_expression(
            &screen.draft,
            &runtime._editor_catalog,
            root,
            &shell.selected_expression_path,
        )
    };
    let Ok(candidates) = candidates else {
        return false;
    };
    if !candidates
        .iter()
        .any(|candidate| candidate.stage_id == stage_id)
    {
        return false;
    }
    let Some(reference) = selected_reference_mut(shell) else {
        return false;
    };
    reference.select_stage(stage_id);
    true
}

pub(super) fn select_field(shell: &mut Shell, field_id: DecisionFieldId) -> Result<(), String> {
    let path = shell.selected_expression_path.clone();
    let (snapshot, catalog, expression) = {
        let runtime = shell
            .started
            .as_ref()
            .ok_or_else(|| "应用尚未启动".to_string())?;
        let form = shell
            .edit_form
            .as_ref()
            .ok_or_else(|| "当前不在编辑模式".to_string())?;
        let root = match &form.decision_rule {
            DecisionRuleForm::Expression(root) => root,
            DecisionRuleForm::AlwaysPass | DecisionRuleForm::AlwaysFail => {
                return Err("当前判定规则没有可编辑表达式".into());
            }
        };
        let draft = match &runtime.snapshot.screen {
            Screen::Edit(screen) => screen.draft.clone(),
            _ => return Err("当前不在编辑模式".into()),
        };
        (draft, runtime._editor_catalog.clone(), root.clone())
    };

    let candidates = reference_candidates_for_expression(&snapshot, &catalog, &expression, &path)
        .map_err(|error| format!("{error:?}"))?;
    let Some(reference) = selected_reference_mut(shell) else {
        return Err("选中的节点不是阶段输出引用".into());
    };
    select_field_from_candidates(reference, field_id, &candidates)
        .map_err(|error| error.to_string())
}

fn selected_reference_mut(shell: &mut Shell) -> Option<&mut StageOutputRefForm> {
    let path = shell.selected_expression_path.clone();
    let form = shell.edit_form.as_mut()?;
    let root = match &mut form.decision_rule {
        DecisionRuleForm::Expression(root) => root,
        DecisionRuleForm::AlwaysPass | DecisionRuleForm::AlwaysFail => return None,
    };
    match root.node_mut(&path) {
        Some(ExpressionNodeForm::StageOutputRef { reference }) => Some(reference),
        _ => None,
    }
}

#[cfg(test)]
#[path = "expression_selection_tests.rs"]
mod tests;
