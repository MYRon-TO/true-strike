//! Shape authoring controls and fixed-source candidate preview.

use super::*;
use iced::widget::{column, row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuthoringPlacement {
    NewStage,
    ExistingStage,
}

pub(super) fn new_stage_view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> Element<'a, Message> {
    view(shell, screen, AuthoringPlacement::NewStage)
}

pub(super) fn existing_stage_view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> Option<Element<'a, Message>> {
    (placement_for_selected(shell, screen) == Some(AuthoringPlacement::ExistingStage))
        .then(|| view(shell, screen, AuthoringPlacement::ExistingStage))
}

pub(super) fn placement_for_selected(
    shell: &Shell,
    screen: &EditScreenSnapshot,
) -> Option<AuthoringPlacement> {
    selected_shape(shell, screen).then_some(AuthoringPlacement::ExistingStage)
}

fn selected_shape(shell: &Shell, screen: &EditScreenSnapshot) -> bool {
    shell.stage_selection.selected().is_some_and(|selected| {
        edit::stages(&screen.draft, shell.edit_channel.as_ref())
            .iter()
            .any(|stage| {
                &stage.stage_id == selected
                    && matches!(
                        screen.draft.editors.get(&stage.stage_id),
                        Some(EditorValues::Shape(..))
                    )
            })
    })
}

fn view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    placement: AuthoringPlacement,
) -> Element<'a, Message> {
    let selected_shape = selected_shape(shell, screen);
    let existing = placement == AuthoringPlacement::ExistingStage;
    let can_extract = shell.edit_preview().is_some()
        && operator_editor::supports_authoring(
            shell,
            if existing {
                shell.stage_selection.selected()
            } else {
                None
            },
            crate::application::editing::OperatorAuthoringCapability::ShapeTemplate,
        );
    let locked = operator_editor::editor_locked(shell);
    let field = |label: &'a str, value: &'a str, kind| {
        operator_editor::labeled_input(
            label,
            value,
            move |value| Message::EditShapeField(kind, value),
            locked,
        )
    };
    let form = &shell.shape_form;
    use crate::gui::tolerance::{ToleranceEditMode, TolerancePercentState};
    let slider_percent = match form.tolerance_percent_state {
        TolerancePercentState::Mapped(percent) => percent,
        TolerancePercentState::Custom => crate::gui::tolerance::DEFAULT_TOLERANCE_PERCENT,
    };
    let tolerance_controls = column![
        row![
            style::compact_action(
                "简化",
                (!locked).then_some(Message::SetShapeToleranceMode(
                    ToleranceEditMode::Simplified
                ))
            ),
            style::compact_action(
                "详细",
                (!locked).then_some(Message::SetShapeToleranceMode(ToleranceEditMode::Detailed))
            ),
            style::muted(match form.tolerance_percent_state {
                TolerancePercentState::Mapped(percent) => format!("当前容错度：{percent}%"),
                TolerancePercentState::Custom => "当前容错度：自定义".into(),
            }),
        ]
        .spacing(6)
        .width(Length::Fill)
        .align_y(iced::Alignment::Center)
        .wrap(),
        match form.tolerance_edit_mode {
            ToleranceEditMode::Simplified => {
                let slider: Element<'_, Message> = iced::widget::slider(
                    0..=100,
                    slider_percent,
                    Message::SetShapeTolerancePercent,
                )
                .into();
                column![
                    slider,
                    iced::widget::text_input("整数 0..100", &form.tolerance_percent_input.text)
                        .on_input_maybe((!locked).then_some(Message::EditShapeTolerancePercent)),
                    style::error(form.tolerance_percent_input.error.unwrap_or("")),
                ]
                .spacing(4)
                .width(Length::Fill)
            }
            ToleranceEditMode::Detailed => column![
                field(
                    "最大匹配距离（推荐 3）",
                    &form.maximum_match_distance,
                    ShapeField::MaximumMatchDistance
                ),
                field(
                    "最小覆盖率（推荐 0.77）",
                    &form.minimum_edge_coverage,
                    ShapeField::MinimumCoverage
                ),
                field(
                    "最大缺失率（推荐 0.23）",
                    &form.maximum_missing_ratio,
                    ShapeField::MaximumMissingRatio
                )
            ]
            .spacing(4)
            .width(Length::Fill),
        }
    ]
    .spacing(4)
    .width(Length::Fill);
    let mut panel = column![style::muted(if existing {
        "轮廓阶段参数与重新提取"
    } else {
        "新增轮廓阶段"
    })];
    if !existing {
        panel = panel.push(operator_editor::labeled_input(
            "阶段显示名称",
            &shell.shape_display_name,
            Message::EditShapeDisplayName,
            locked,
        ));
    }
    panel = panel.push(
        column![
            row![
                field("search_roi.x", &form.search_roi_x, ShapeField::SearchRoiX),
                field("search_roi.y", &form.search_roi_y, ShapeField::SearchRoiY)
            ]
            .spacing(4)
            .width(Length::Fill)
            .wrap(),
            row![
                field(
                    "search_roi.width",
                    &form.search_roi_width,
                    ShapeField::SearchRoiWidth
                ),
                field(
                    "search_roi.height",
                    &form.search_roi_height,
                    ShapeField::SearchRoiHeight
                )
            ]
            .spacing(4)
            .width(Length::Fill)
            .wrap(),
            row![
                field(
                    "低阈值",
                    &form.preprocessing.low_threshold,
                    ShapeField::LowThreshold
                ),
                field(
                    "高阈值",
                    &form.preprocessing.high_threshold,
                    ShapeField::HighThreshold
                )
            ]
            .spacing(4)
            .width(Length::Fill)
            .wrap(),
            row![
                field(
                    "最大 X 平移（推荐 15）",
                    &form.maximum_translation_x_px,
                    ShapeField::MaximumTranslationX
                ),
                field(
                    "最大 Y 平移（推荐 15）",
                    &form.maximum_translation_y_px,
                    ShapeField::MaximumTranslationY
                )
            ]
            .spacing(4)
            .width(Length::Fill)
            .wrap(),
            row![field(
                "最大旋转（推荐 5°）",
                &form.maximum_rotation_deg,
                ShapeField::MaximumRotation
            )]
            .spacing(4)
            .width(Length::Fill)
            .wrap(),
            tolerance_controls,
            row![
                style::primary_action(
                    "提取新阶段候选",
                    (!existing
                        && can_extract
                        && !shell.command_in_flight
                        && shell.modify_observation.is_none()
                        && matches!(shell.color_extraction, ColorExtractionState::Idle)
                        && matches!(
                            shell.shape_authoring,
                            ShapeAuthoringState::SelectingNewStageRoi { .. }
                        ))
                    .then_some(Message::ExtractNewShape)
                ),
                style::action(
                    "重新提取当前轮廓阶段",
                    (existing
                        && can_extract
                        && !locked
                        && selected_shape
                        && shell.shape_authoring.is_idle())
                    .then_some(Message::ExtractExistingShape)
                ),
                style::primary_action(
                    "更新参数",
                    (existing && !locked && selected_shape && shell.shape_authoring.is_idle())
                        .then_some(Message::SubmitShapeParameters)
                ),
                style::action(
                    "取消提取",
                    (shell.shape_authoring.extracting_for(if existing {
                        shell.stage_selection.selected()
                    } else {
                        None
                    }))
                    .then_some(Message::CancelShapeAuthoring)
                ),
                style::action(
                    "取消新增",
                    (!existing
                        && matches!(
                            shell.shape_authoring,
                            ShapeAuthoringState::SelectingNewStageRoi { .. }
                        ))
                    .then_some(Message::CancelNewStage)
                ),
            ]
            .spacing(6)
            .wrap(),
        ]
        .spacing(8)
        .width(Length::Fill),
    );
    if let Some(candidate) = shell
        .shape_authoring
        .candidate()
        .filter(|candidate| candidate.token().stage_id().is_some() == existing)
    {
        let summary = &candidate.preview;
        panel = panel.push(style::inset(
            column![
                style::muted(format!(
                    "通道 {} · 固定帧 #{} · 轮廓候选（尚未应用）",
                    candidate.channel_id().as_str(),
                    candidate.token().frame_id().get()
                )),
                style::muted(format!(
                    "搜索 ROI：x={} y={} width={} height={}",
                    candidate.search_roi.x,
                    candidate.search_roi.y,
                    candidate.search_roi.width,
                    candidate.search_roi.height
                )),
                style::muted(format!(
                    "候选边缘：{} 点，密度 {:.6}",
                    candidate.preview.edge_count, candidate.preview.edge_density
                )),
                style::muted(format!(
                    "原始边缘：{} 点，边界过滤：{} 点（{:.2}%）",
                    candidate.preview.raw_edge_count,
                    candidate.preview.border_filtered_edge_count,
                    candidate.preview.border_filtered_edge_ratio * 100.0
                )),
                style::muted(format!(
                    "模板边界：({}, {}) - ({}, {})",
                    candidate.preview.bounds.min_x,
                    candidate.preview.bounds.min_y,
                    candidate.preview.bounds.max_x,
                    candidate.preview.bounds.max_y
                )),
                style::muted(format!(
                    "模板摘要：{}×{}，{} 点；模板编码不可手工编辑",
                    summary.canonical_width, summary.canonical_height, summary.edge_count
                )),
                roi::shape_candidate_preview(candidate),
                operator_editor::candidate_actions(
                    Message::ConfirmShapeCandidate,
                    if existing {
                        Message::CancelShapeAuthoring
                    } else {
                        Message::CancelNewStage
                    },
                    !shell.command_in_flight && shell.modify_observation.is_none(),
                ),
            ]
            .spacing(6)
            .width(Length::Fill),
        ));
    }
    panel.width(Length::Fill).into()
}
