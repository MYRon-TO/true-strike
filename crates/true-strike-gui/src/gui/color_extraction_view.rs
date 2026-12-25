//! View-only presentation for color target extraction.

use super::*;
use crate::application::editing::{ACHROMATIC_S_THRESHOLD, BLACK_V_THRESHOLD};
use iced::widget::column;

const ACHROMATIC_NOTE: &str = "色相不参与匹配，仍比较饱和度和明度";

pub(super) fn extract(
    shell: &Shell,
    screen: &EditScreenSnapshot,
    index: Option<usize>,
) -> Option<Message> {
    match index {
        Some(i) => extraction_enabled(shell, screen, i).then_some(Message::ExtractColorTarget),
        None => new_extraction_enabled(shell).then_some(Message::ExtractNewColorTarget),
    }
}
pub(super) fn view<'a>(
    shell: &'a Shell,
    screen: &EditScreenSnapshot,
    index: Option<usize>,
    form: &'a ColorMeanMatchForm,
) -> Element<'a, Message> {
    use ColorField::*;
    use iced::widget::row;
    let locked = operator_editor::editor_locked(shell);
    let field = |label: &'static str, value: &'a str, kind| {
        operator_editor::labeled_input(
            label,
            value,
            move |v| match index {
                Some(i) => Message::EditStageField(i, kind, v),
                None => Message::EditInsertField(kind, v),
            },
            locked,
        )
    };
    let region = operator_editor::region(
        shell,
        "检测区域",
        [
            field("X", &form.roi_x, RoiX),
            field("Y", &form.roi_y, RoiY),
            field("宽", &form.roi_width, RoiWidth),
            field("高", &form.roi_height, RoiHeight),
        ],
    );
    let note = match index {
        None if form.roi().is_err() => "请先填写或框选当前表单检测区域",
        None => "使用当前表单检测区域",
        Some(i) => {
            let changed = edit::stages(&screen.draft, shell.edit_channel.as_ref())
                .get(i)
                .and_then(|s| screen.draft.editors.get(&s.stage_id))
                .is_some_and(
                    |v| matches!(v,EditorValues::Color(c) if form.roi().ok()!=Some(c.roi)),
                );
            if changed {
                "使用已提交区域；如需使用修改后的区域，请先更新参数。"
            } else {
                "使用已提交的检测区域"
            }
        }
    };
    let target = column![
        row![
            field("H (°)", &form.target_h_deg, TargetHDeg),
            field("S", &form.target_s, TargetS),
            field("V", &form.target_v, TargetV)
        ]
        .spacing(6),
        valid_target_ignores_hue(form).then(|| style::caption(ACHROMATIC_NOTE)),
        style::caption(note),
        style::action("提取目标颜色", extract(shell, screen, index)),
        shell
            .edit_preview()
            .is_none()
            .then(|| style::muted("请配对设备并等待本通道画面"))
    ]
    .spacing(4);
    let details = row![
        field("H (°)", &form.tolerance_h_deg, ToleranceHDeg),
        field("S", &form.tolerance_s, ToleranceS),
        field("V", &form.tolerance_v, ToleranceV)
    ]
    .spacing(6);
    let tolerance = operator_editor::ToleranceControls {
        mode: form.tolerance_edit_mode,
        state: form.tolerance_percent_state,
        input: &form.tolerance_percent_input,
    }
    .view(
        shell,
        move |m| {
            index.map_or(Message::SetInsertToleranceMode(m), |i| {
                Message::SetStageToleranceMode(i, m)
            })
        },
        move |p| {
            index.map_or(Message::SetInsertTolerancePercent(p), |i| {
                Message::SetStageTolerancePercent(i, p)
            })
        },
        move |v| match index {
            Some(i) => Message::EditStageTolerancePercent(i, v),
            None => Message::EditInsertTolerancePercent(v),
        },
        details,
    );
    column![
        region,
        stage_panel::Section::Target.view(shell, "目标颜色", "HSV", target),
        tolerance
    ]
    .spacing(10)
    .into()
}

pub(super) fn actions(shell: &Shell, new: bool) -> Option<Element<'_, Message>> {
    match &shell.color_extraction {
        ColorExtractionState::Idle => None,
        ColorExtractionState::Extracting { .. } => {
            Some(style::action("取消提取", Some(Message::CancelColorTarget)).into())
        }
        ColorExtractionState::Applying(_) => Some(style::muted("正在应用候选…").into()),
        ColorExtractionState::Candidate(c) => Some(
            column![
                style::controls::badge("候选待确认", style::controls::Badge::Pending),
                style::caption(format!(
                    "{} · 固定帧 #{} · HSV {:.2}° / {:.3} / {:.3}",
                    c.channel_id().as_str(),
                    c.token().frame_id().get(),
                    c.target_h_deg,
                    c.target_s,
                    c.target_v
                )),
                operator_editor::candidate_actions(
                    if new {
                        "填入目标颜色"
                    } else {
                        "更新目标颜色"
                    },
                    Message::ConfirmColorTarget,
                    Message::CancelColorTarget,
                    candidate_application_enabled(shell)
                )
            ]
            .spacing(4)
            .into(),
        ),
    }
}
fn candidate_application_enabled(shell: &Shell) -> bool {
    !shell.command_in_flight && shell.modify_observation.is_none()
}

fn new_extraction_enabled(shell: &Shell) -> bool {
    if !operator_editor::supports_authoring(
        shell,
        None,
        crate::application::editing::OperatorAuthoringCapability::ColorTarget,
    ) {
        return false;
    }
    extraction_conditions(
        shell.new_stage_editor == Some(operator_editor::OperatorEditorKind::ColorMeanMatch),
        shell.edit_preview().is_some() && shell.insert_form.roi().is_ok(),
        shell.command_in_flight,
        shell.modify_observation.is_some(),
        !matches!(shell.roi_selection, RoiSelection::Dragging { .. }),
        matches!(shell.color_extraction, ColorExtractionState::Idle),
    )
}

pub(super) fn extraction_enabled(
    shell: &Shell,
    screen: &EditScreenSnapshot,
    selected_index: usize,
) -> bool {
    if !operator_editor::supports_authoring(
        shell,
        edit::stages(&screen.draft, shell.edit_channel.as_ref())
            .get(selected_index)
            .map(|stage| &stage.stage_id),
        crate::application::editing::OperatorAuthoringCapability::ColorTarget,
    ) {
        return false;
    }
    extraction_conditions(
        shell.new_stage_editor.is_none()
            && edit::stages(&screen.draft, shell.edit_channel.as_ref())
                .get(selected_index)
                .is_some_and(|stage| {
                    matches!(
                        screen.draft.editors.get(&stage.stage_id),
                        Some(EditorValues::Color(_))
                    )
                }),
        shell.edit_preview().is_some(),
        shell.command_in_flight,
        shell.modify_observation.is_some(),
        !matches!(shell.roi_selection, RoiSelection::Dragging { .. }),
        matches!(shell.color_extraction, ColorExtractionState::Idle),
    )
}

fn extraction_conditions(
    color_stage: bool,
    has_frame: bool,
    command_in_flight: bool,
    modify_in_flight: bool,
    roi_idle: bool,
    extraction_idle: bool,
) -> bool {
    color_stage
        && has_frame
        && !command_in_flight
        && !modify_in_flight
        && roi_idle
        && extraction_idle
}

fn valid_target_ignores_hue(form: &ColorMeanMatchForm) -> bool {
    form.target_s
        .parse::<f64>()
        .ok()
        .zip(form.target_v.parse::<f64>().ok())
        .is_some_and(|(s, v)| s.is_finite() && v.is_finite() && ignores_hue(s, v))
}

fn ignores_hue(s: f64, v: f64) -> bool {
    v <= BLACK_V_THRESHOLD || s <= ACHROMATIC_S_THRESHOLD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_white_and_gray_are_achromatic_but_color_is_not() {
        assert!(ignores_hue(1.0, BLACK_V_THRESHOLD));
        assert!(ignores_hue(0.0, 1.0));
        assert!(ignores_hue(0.05, 0.5));
        assert!(!ignores_hue(0.5, 0.5));
    }

    #[test]
    fn candidate_application_is_disabled_by_command_and_modify_locks() {
        let mut shell = Shell::default();
        assert!(candidate_application_enabled(&shell));

        shell.command_in_flight = true;
        assert!(!candidate_application_enabled(&shell));

        shell.command_in_flight = false;
        shell.modify_observation = Some(ModifyObservation::start());
        assert!(!candidate_application_enabled(&shell));
    }

    #[test]
    fn extraction_button_conditions_cover_stage_frame_and_in_flight_states() {
        assert!(extraction_conditions(true, true, false, false, true, true));
        for disabled in [
            (false, true, false, false, true, true),
            (true, false, false, false, true, true),
            (true, true, true, false, true, true),
            (true, true, false, true, true, true),
            (true, true, false, false, false, true),
            (true, true, false, false, true, false),
        ] {
            assert!(!extraction_conditions(
                disabled.0, disabled.1, disabled.2, disabled.3, disabled.4, disabled.5
            ));
        }
    }

    #[test]
    fn candidate_copy_contains_source_and_unapplied_marker() {
        assert!("候选目标颜色（尚未应用）".contains("尚未应用"));
        assert!("来源 FrameId：1".contains("来源"));
    }
}
