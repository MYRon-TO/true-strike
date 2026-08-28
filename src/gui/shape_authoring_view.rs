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
        screen.draft.stages.iter().any(|stage| {
            &stage.stage_id == selected
                && stage.operator_id.as_str() == shape_authoring::SHAPE_TEMPLATE_MATCH_OPERATOR_ID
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
    let locked = shell.command_in_flight
        || shell.modify_observation.is_some()
        || shell.shape_authoring.is_busy()
        || !matches!(shell.color_extraction, ColorExtractionState::Idle);
    let field = |label: &'a str, value: &'a str, kind| {
        let input = text_input(label, value);
        if locked {
            input
        } else {
            input.on_input(move |value| Message::EditShapeField(kind, value))
        }
    };
    let form = &shell.shape_form;
    let mut panel = column![
        text(if existing {
            "轮廓阶段参数与重新提取"
        } else {
            "新增轮廓阶段"
        })
        .size(18)
    ];
    if !existing && shell.shape_authoring.is_idle() {
        return panel
            .push(
                button("开始新增轮廓").on_press_maybe((!locked).then_some(Message::BeginNewShape)),
            )
            .into();
    }
    if !existing {
        panel = panel.push(if locked {
            text_input("阶段显示名称", &shell.shape_display_name)
        } else {
            text_input("阶段显示名称", &shell.shape_display_name)
                .on_input(Message::EditShapeDisplayName)
        });
    }
    panel = panel.push(
        column![
            row![
                field("search_roi.x", &form.search_roi_x, ShapeField::SearchRoiX),
                field("search_roi.y", &form.search_roi_y, ShapeField::SearchRoiY)
            ]
            .spacing(4),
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
            .spacing(4),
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
            .spacing(4),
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
            .spacing(4),
            row![
                field(
                    "最大旋转（推荐 5°）",
                    &form.maximum_rotation_deg,
                    ShapeField::MaximumRotation
                ),
                field(
                    "最大匹配距离（推荐 3）",
                    &form.maximum_match_distance,
                    ShapeField::MaximumMatchDistance
                )
            ]
            .spacing(4),
            row![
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
            .spacing(4),
            row![
                button("提取新阶段候选").on_press_maybe(
                    (!existing
                        && !shell.command_in_flight
                        && shell.modify_observation.is_none()
                        && matches!(shell.color_extraction, ColorExtractionState::Idle)
                        && matches!(
                            shell.shape_authoring,
                            ShapeAuthoringState::SelectingNewStageRoi { .. }
                        ))
                    .then_some(Message::ExtractNewShape)
                ),
                button("重新提取当前轮廓阶段").on_press_maybe(
                    (existing && !locked && selected_shape && shell.shape_authoring.is_idle())
                        .then_some(Message::ExtractExistingShape)
                ),
                button("普通参数更新").on_press_maybe(
                    (existing && !locked && selected_shape && shell.shape_authoring.is_idle())
                        .then_some(Message::SubmitShapeParameters)
                ),
                button("取消提取").on_press_maybe(
                    (shell.shape_authoring.extracting_for(if existing {
                        shell.stage_selection.selected()
                    } else {
                        None
                    }))
                    .then_some(Message::CancelShapeAuthoring)
                ),
            ]
            .spacing(4),
        ]
        .spacing(5),
    );
    if let Some(candidate) = shell
        .shape_authoring
        .candidate()
        .filter(|candidate| candidate.optional_source_stage_id.is_some() == existing)
    {
        let summary = form::ShapeTemplateSummary::from_template(&candidate.template);
        panel = panel.push(
            column![
                text("候选预览（固定使用提取时 source_frame，尚未应用）"),
                text(format!(
                    "搜索 ROI：x={} y={} width={} height={}",
                    candidate.search_roi.x,
                    candidate.search_roi.y,
                    candidate.search_roi.width,
                    candidate.search_roi.height
                )),
                text(format!(
                    "候选边缘：{} 点，密度 {:.6}",
                    candidate.edge_count, candidate.edge_density
                )),
                text(format!(
                    "模板边界：({}, {}) - ({}, {})",
                    candidate.template_bounds.min_x,
                    candidate.template_bounds.min_y,
                    candidate.template_bounds.max_x,
                    candidate.template_bounds.max_y
                )),
                text(format!(
                    "模板摘要：{}×{}，{} 点；模板编码不可手工编辑",
                    summary.canonical_width, summary.canonical_height, summary.edge_count
                )),
                roi::shape_candidate_preview(candidate),
                row![
                    button("应用候选").on_press_maybe(
                        (!shell.command_in_flight && shell.modify_observation.is_none())
                            .then_some(Message::ConfirmShapeCandidate)
                    ),
                    button("取消候选").on_press_maybe(
                        (!shell.command_in_flight && shell.modify_observation.is_none())
                            .then_some(Message::CancelShapeAuthoring)
                    )
                ]
                .spacing(6),
            ]
            .spacing(4),
        );
    }
    panel.into()
}
