//! Typed iced controls for editing stage-output references.

use std::fmt;

use iced::{
    Element, Length,
    widget::{column, pick_list},
};

use crate::{
    app_controller::snapshot::DraftConfigSnapshot,
    domain::id::{ChannelId, DecisionFieldId, StageId},
    gui::{
        Message,
        expression::{ExpressionNodeForm, StageOutputRefForm},
        reference_candidates::{
            ReferenceCandidate, ReferenceCandidateError, ReferenceStatus, channel_groups,
            reference_candidates_for_expression, reference_channel, reference_status_at,
            stage_groups,
        },
        style,
    },
    scheme::{ExpressionType, OperatorEditorCatalog},
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Choice<T> {
    id: T,
    label: String,
}

impl<T> fmt::Display for Choice<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.label)
    }
}

fn channel_choices(candidates: &[ReferenceCandidate]) -> Vec<Choice<ChannelId>> {
    channel_groups(candidates)
        .map(|group| {
            let channel = &group[0];
            Choice {
                id: channel.channel_id.clone(),
                label: format!(
                    "{} ({})",
                    channel.channel_display_name,
                    channel.channel_id.as_str()
                ),
            }
        })
        .collect()
}

fn stage_choices(channel: &[ReferenceCandidate]) -> Vec<Choice<StageId>> {
    stage_groups(channel)
        .map(|group| Choice {
            id: group[0].stage_id.clone(),
            label: group[0].display_label(),
        })
        .collect()
}

fn field_choices(fields: &[ReferenceCandidate]) -> Vec<Choice<DecisionFieldId>> {
    fields
        .iter()
        .map(|candidate| Choice {
            id: candidate.field_id.clone(),
            label: format!(
                "{}（类型：{}）",
                candidate.field_id.as_str(),
                expression_type_label(candidate.value_type)
            ),
        })
        .collect()
}

fn selector<T: Clone + PartialEq + 'static>(
    label: &'static str,
    choices: Vec<Choice<T>>,
    current: Option<&T>,
    locked: bool,
    select: impl Fn(T) -> Message + 'static,
) -> Element<'static, Message> {
    let selected = choices
        .iter()
        .find(|choice| Some(&choice.id) == current)
        .cloned();
    let view = column![style::muted(label)].spacing(4);
    if locked || choices.is_empty() {
        view.push(style::body(
            selected.map_or_else(|| "—".into(), |choice| choice.label),
        ))
        .into()
    } else {
        view.push(
            pick_list(choices, selected, move |choice| select(choice.id))
                .width(Length::Fill)
                .placeholder(format!("选择{label}")),
        )
        .into()
    }
}

pub(super) fn stage_output_ref_view<'a>(
    reference: &'a StageOutputRefForm,
    root: &'a ExpressionNodeForm,
    selected_path: &'a [usize],
    snapshot: &'a DraftConfigSnapshot,
    catalog: &'a OperatorEditorCatalog,
    locked: bool,
) -> Element<'a, Message> {
    let status = reference_status_at(snapshot, catalog, root, selected_path, reference);
    let choices = reference_candidates_for_expression(snapshot, catalog, root, selected_path);
    let mut view = column![].spacing(6).width(Length::Fill);
    if let Some(message) = status_message(&status, reference) {
        view = match status {
            ReferenceStatus::StageUnselected { .. } | ReferenceStatus::FieldUnselected { .. } => {
                view.push(style::muted(message))
            }
            _ => view.push(style::error(message)),
        };
    }
    let candidates = match choices {
        Ok(candidates) => candidates,
        Err(error) => {
            return view
                .push(style::muted(candidate_error_message(&error)))
                .into();
        }
    };
    let channel_id = reference_channel(snapshot, reference);
    let channel = channel_groups(&candidates)
        .find(|group| Some(&group[0].channel_id) == channel_id)
        .unwrap_or_default();
    view = view
        .push(selector(
            "通道",
            channel_choices(&candidates),
            channel_id,
            locked,
            Message::SelectExpressionChannel,
        ))
        .push(selector(
            "阶段",
            stage_choices(channel),
            reference.stage_id.as_ref(),
            locked,
            Message::SelectExpressionStage,
        ));
    if let Some(stage) = &reference.stage_id {
        let fields = stage_groups(channel)
            .find(|group| group[0].stage_id == *stage)
            .unwrap_or_default();
        let stage = stage.clone();
        view = view.push(selector(
            "字段",
            field_choices(fields),
            reference.field_id.as_ref(),
            locked,
            move |field| Message::SelectExpressionField(stage.clone(), field),
        ));
        if fields.is_empty()
            && matches!(
                status,
                ReferenceStatus::FieldUnselected { .. } | ReferenceStatus::TypeMismatch { .. }
            )
        {
            view = view.push(style::muted("该阶段没有兼容字段，请选择其他阶段"));
        }
    } else {
        view = view.push(style::muted("字段")).push(style::body("—"));
    }
    view.into()
}

fn status_message(status: &ReferenceStatus, reference: &StageOutputRefForm) -> Option<String> {
    let ids = || {
        format!(
            "原 StageId：{}；原 FieldId：{}",
            reference
                .stage_id
                .as_ref()
                .map_or("未选择", StageId::as_str),
            reference
                .field_id
                .as_ref()
                .map_or("未选择", DecisionFieldId::as_str)
        )
    };
    match status {
        ReferenceStatus::StageMissing { .. } => {
            Some(format!("引用失效：阶段不存在（已删除）；{}", ids()))
        }
        ReferenceStatus::StageDisabled { .. } => Some(format!("引用失效：阶段已禁用；{}", ids())),
        ReferenceStatus::FieldMissing { .. } => Some(format!("引用失效：字段不存在；{}", ids())),
        ReferenceStatus::TypeMismatch { candidate } => Some(format!(
            "引用失效：类型不符（{:?}）；{}",
            candidate.value_type,
            ids()
        )),
        ReferenceStatus::CatalogInconsistent { .. } => {
            Some(format!("契约错误：目录与草稿不一致；{}", ids()))
        }
        ReferenceStatus::StageUnselected { .. } if reference.pending_channel_id.is_none() => {
            Some("尚未选择通道".into())
        }
        ReferenceStatus::StageUnselected { .. } => Some("尚未选择阶段".into()),
        ReferenceStatus::FieldUnselected { .. } => Some("尚未选择字段".into()),
        ReferenceStatus::Valid { .. } => None,
    }
}

fn candidate_error_message(error: &ReferenceCandidateError) -> String {
    match error {
        ReferenceCandidateError::MissingOperator { .. }
        | ReferenceCandidateError::CatalogInconsistent { .. } => {
            "契约错误：目录与草稿不一致".into()
        }
        ReferenceCandidateError::NoEnabledStage => "没有启用阶段".into(),
        ReferenceCandidateError::NoDecisionField => "没有字段：启用阶段没有公开判定字段".into(),
        ReferenceCandidateError::NoCompatibleField => {
            "没有兼容字段：当前表达式位置没有匹配类型的字段".into()
        }
        ReferenceCandidateError::ExpressionTypeConflict { value_type } => format!(
            "表达式上下文冲突：顺序比较只支持 Int64/Float64；当前已知类型 {} 不兼容",
            expression_type_label(*value_type)
        ),
        ReferenceCandidateError::InvalidExpressionPath => "选中的表达式节点已失效/路径无效".into(),
    }
}

fn expression_type_label(value_type: ExpressionType) -> &'static str {
    match value_type {
        ExpressionType::Bool => "Bool",
        ExpressionType::Int64 => "Int64",
        ExpressionType::Float64 => "Float64",
        ExpressionType::String => "String",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::id::OperatorId;

    fn candidate(
        stage: &str,
        name: &str,
        operator: &str,
        field: &str,
        value_type: ExpressionType,
    ) -> ReferenceCandidate {
        ReferenceCandidate {
            channel_id: crate::gui::main_channel(),
            channel_display_name: "Main".into(),
            stage_id: StageId::new(stage).unwrap(),
            stage_display_name: name.into(),
            operator_id: OperatorId::new(operator).unwrap(),
            field_id: DecisionFieldId::new(field).unwrap(),
            value_type,
        }
    }

    #[test]
    fn choices_preserve_order_and_carry_typed_ids() {
        let candidates = vec![
            candidate("first", "Same", "op_a", "a", ExpressionType::Bool),
            candidate("first", "Same", "op_a", "b", ExpressionType::Int64),
            candidate("second", "Same", "op_b", "a", ExpressionType::String),
        ];
        let stages = stage_choices(&candidates);
        assert_eq!(stages.len(), 2);
        assert_eq!(stages[0].id.as_str(), "first");
        assert_eq!(stages[1].id.as_str(), "second");
        assert_eq!(channel_choices(&candidates)[0].to_string(), "Main (main)");
        assert!(stages[0].to_string().contains("Same"));
        assert!(stages[0].to_string().contains("first"));
        assert!(stages[1].to_string().contains("second"));

        let fields = field_choices(stage_groups(&candidates).next().unwrap());
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].id.as_str(), "a");
        assert!(fields[0].to_string().contains("Bool"));
        assert!(fields[1].to_string().contains("Int64"));
    }

    #[test]
    fn invalid_reference_messages_keep_both_original_ids() {
        let reference = StageOutputRefForm {
            pending_channel_id: None,
            stage_id: Some(StageId::new("old_stage").unwrap()),
            field_id: Some(DecisionFieldId::new("old_field").unwrap()),
        };
        let statuses = [
            (
                ReferenceStatus::StageMissing {
                    stage_id: reference.stage_id.clone().unwrap(),
                    field_id: reference.field_id.clone(),
                },
                "阶段不存在",
            ),
            (
                ReferenceStatus::TypeMismatch {
                    candidate: candidate(
                        "old_stage",
                        "Stage",
                        "op",
                        "old_field",
                        ExpressionType::Int64,
                    ),
                },
                "类型不符",
            ),
            (
                ReferenceStatus::StageDisabled {
                    stage_id: reference.stage_id.clone().unwrap(),
                    field_id: reference.field_id.clone(),
                },
                "阶段已禁用",
            ),
            (
                ReferenceStatus::FieldMissing {
                    stage_id: reference.stage_id.clone().unwrap(),
                    field_id: reference.field_id.clone().unwrap(),
                },
                "字段不存在",
            ),
            (
                ReferenceStatus::CatalogInconsistent {
                    stage_id: reference.stage_id.clone().unwrap(),
                    field_id: reference.field_id.clone(),
                },
                "目录与草稿不一致",
            ),
        ];
        for (status, reason) in statuses {
            let message = status_message(&status, &reference).unwrap();
            assert!(message.contains(reason));
            assert!(message.contains("old_stage"));
            assert!(message.contains("old_field"));
        }
    }

    #[test]
    fn empty_candidate_messages_are_distinct() {
        let messages = [
            candidate_error_message(&ReferenceCandidateError::NoEnabledStage),
            candidate_error_message(&ReferenceCandidateError::NoDecisionField),
            candidate_error_message(&ReferenceCandidateError::NoCompatibleField),
        ];
        assert!(messages[0].contains("没有启用阶段"));
        assert!(messages[1].contains("没有字段"));
        assert!(messages[2].contains("没有兼容字段"));
    }

    #[test]
    fn candidate_error_messages_map_each_non_empty_variant_precisely() {
        let missing_operator = candidate_error_message(&ReferenceCandidateError::MissingOperator {
            stage_id: StageId::new("stage").unwrap(),
            operator_id: OperatorId::new("missing_operator").unwrap(),
        });
        assert!(missing_operator.contains("契约错误"));
        assert!(!missing_operator.contains("表达式上下文冲突"));

        let inconsistent = candidate_error_message(&ReferenceCandidateError::CatalogInconsistent {
            stage_id: StageId::new("stage").unwrap(),
            operator_id: OperatorId::new("operator").unwrap(),
        });
        assert!(inconsistent.contains("契约错误"));

        let type_conflict =
            candidate_error_message(&ReferenceCandidateError::ExpressionTypeConflict {
                value_type: ExpressionType::String,
            });
        assert!(type_conflict.contains("表达式上下文冲突"));
        assert!(type_conflict.contains("Int64/Float64"));
        assert!(type_conflict.contains("String"));
        assert!(!type_conflict.contains("契约错误"));

        let invalid_path = candidate_error_message(&ReferenceCandidateError::InvalidExpressionPath);
        assert!(invalid_path.contains("表达式节点已失效/路径无效"));
        assert!(!invalid_path.contains("契约错误"));
    }
}
