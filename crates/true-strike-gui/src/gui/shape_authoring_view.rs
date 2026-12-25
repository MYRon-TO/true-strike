//! Shape authoring controls and fixed-source candidate preview.

use super::*;
use iced::widget::{column, row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AuthoringPlacement {
    ExistingStage,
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

pub(super) fn extract(shell: &Shell, new: bool) -> Option<Message> {
    let stage = if new {
        None
    } else {
        shell.stage_selection.selected()
    };
    let enabled = !operator_editor::editor_locked(shell)
        && shell.edit_preview().is_some()
        && shell.shape_authoring.candidate().is_none()
        && operator_editor::supports_authoring(
            shell,
            stage,
            crate::application::editing::OperatorAuthoringCapability::ShapeTemplate,
        );
    enabled.then_some(if new {
        Message::ExtractNewShape
    } else {
        Message::ExtractExistingShape
    })
}
pub(super) fn view(shell: &Shell, new: bool) -> Element<'_, Message> {
    use ShapeField::*;
    use stage_panel::Section;
    let locked = operator_editor::editor_locked(shell);
    let form = &shell.shape_form;
    let field = |label, value, kind| {
        operator_editor::labeled_input(
            label,
            value,
            move |v| Message::EditShapeField(kind, v),
            locked,
        )
    };
    let region = operator_editor::region(
        shell,
        "搜索区域",
        [
            field("X", &form.search_roi_x, SearchRoiX),
            field("Y", &form.search_roi_y, SearchRoiY),
            field("宽", &form.search_roi_width, SearchRoiWidth),
            field("高", &form.search_roi_height, SearchRoiHeight),
        ],
    );
    let template = column![
        row![
            field("低阈值", &form.preprocessing.low_threshold, LowThreshold),
            field("高阈值", &form.preprocessing.high_threshold, HighThreshold)
        ]
        .spacing(6),
        style::caption("使用当前表单搜索区域和低、高阈值"),
        style::action(
            if new {
                "提取模板"
            } else {
                "重新提取模板"
            },
            extract(shell, new)
        ),
        shell
            .edit_preview()
            .is_none()
            .then(|| style::muted("请配对设备并等待本通道画面"))
    ]
    .spacing(4);
    let motion = column![
        row![
            field(
                "X 上限 (px)",
                &form.maximum_translation_x_px,
                MaximumTranslationX
            ),
            field(
                "Y 上限 (px)",
                &form.maximum_translation_y_px,
                MaximumTranslationY
            )
        ]
        .spacing(6),
        field("旋转上限 (°)", &form.maximum_rotation_deg, MaximumRotation)
    ]
    .spacing(4);
    let details = column![
        field(
            "最大匹配距离 (px)",
            &form.maximum_match_distance,
            MaximumMatchDistance
        ),
        field(
            "最小覆盖率 (0–1)",
            &form.minimum_edge_coverage,
            MinimumCoverage
        ),
        field(
            "最大缺失率 (0–1)",
            &form.maximum_missing_ratio,
            MaximumMissingRatio
        )
    ]
    .spacing(4);
    let tolerance = operator_editor::ToleranceControls {
        mode: form.tolerance_edit_mode,
        state: form.tolerance_percent_state,
        input: &form.tolerance_percent_input,
    }
    .view(
        shell,
        Message::SetShapeToleranceMode,
        Message::SetShapeTolerancePercent,
        Message::EditShapeTolerancePercent,
        details,
    );
    column![
        region,
        Section::Template.view(shell, "模板提取", "", template),
        Section::Motion.view(shell, "允许位移与旋转", "", motion),
        tolerance
    ]
    .spacing(10)
    .into()
}

pub(super) fn actions(shell: &Shell, new: bool) -> Option<Element<'_, Message>> {
    let cancel = Message::CancelShapeAuthoring;
    if shell.shape_authoring.extracting_for(if new {
        None
    } else {
        shell.stage_selection.selected()
    }) {
        return Some(style::action("取消提取", Some(cancel)).into());
    }
    let c = shell.shape_authoring.candidate()?;
    Some(
        column![
            style::controls::badge("候选待确认", style::controls::Badge::Pending),
            style::caption(format!(
                "{} · 固定帧 #{} · 有效边缘 {} · 密度 {:.4}",
                c.channel_id().as_str(),
                c.token().frame_id().get(),
                c.preview.edge_count,
                c.preview.edge_density
            )),
            operator_editor::candidate_actions(
                if new {
                    "应用模板并新增阶段"
                } else {
                    "更新模板与提取参数"
                },
                Message::ConfirmShapeCandidate,
                cancel,
                !operator_editor::editor_locked(shell)
            )
        ]
        .spacing(4)
        .into(),
    )
}
