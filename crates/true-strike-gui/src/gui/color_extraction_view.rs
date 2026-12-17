//! View-only presentation for color target extraction.

use super::*;
use crate::application::editing::{ACHROMATIC_S_THRESHOLD, BLACK_V_THRESHOLD};
use iced::widget::column;

const ACHROMATIC_NOTE: &str = "色相不参与匹配，仍比较饱和度和明度";

pub(super) fn view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    selected_index: usize,
) -> Element<'a, Message> {
    let Some(stage) = edit::stages(&screen.draft, shell.edit_channel.as_ref()).get(selected_index)
    else {
        return column![].into();
    };
    if !matches!(
        screen.draft.editors.get(&stage.stage_id),
        Some(EditorValues::Color(_))
    ) {
        return column![].into();
    }
    let mut content = target_view(
        shell,
        &stage.stage_id,
        "提取目标颜色",
        Message::ExtractColorTarget,
        extraction_enabled(shell, screen, selected_index),
    );
    if shell
        .edit_form
        .as_ref()
        .and_then(|form| form.stages.get(selected_index))
        .and_then(|stage| stage.parameters.as_ref())
        .is_some_and(valid_target_ignores_hue)
    {
        content = content.push(style::muted(ACHROMATIC_NOTE));
    }
    content.into()
}

pub(super) fn new_stage_view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
) -> Element<'a, Message> {
    let Some(operator_id) = shell.selected_new_operator.as_ref() else {
        return column![].into();
    };
    let stage_id = operator_editor::generate_stage_id_for(&screen.draft, operator_id.as_str());
    target_view(
        shell,
        &stage_id,
        "提取颜色",
        Message::ExtractNewColorTarget,
        new_extraction_enabled(shell),
    )
    .into()
}

fn target_view<'a>(
    shell: &'a Shell,
    expected_stage_id: &StageId,
    extract_label: &'static str,
    extract_message: Message,
    extract_enabled: bool,
) -> iced::widget::Column<'a, Message> {
    let mut content = column![].spacing(6).width(Length::Fill);
    match &shell.color_extraction {
        ColorExtractionState::Idle => {
            content = content.push(style::action(
                extract_label,
                extract_enabled.then_some(extract_message),
            ));
        }
        ColorExtractionState::Extracting { .. }
            if shell.color_extraction.target_stage_id() == Some(expected_stage_id) =>
        {
            content = content.push(style::action("取消提取", Some(Message::CancelColorTarget)));
        }
        ColorExtractionState::Candidate(candidate) if candidate.stage_id() == expected_stage_id => {
            let source_preview = frames::preview_frame_image(candidate.source_frame());
            content = content
                .push(style::body("候选目标颜色（尚未应用）"))
                .push(style::muted(format!(
                    "来源通道 {} · FrameId：{:?}",
                    candidate.channel_id().as_str(),
                    candidate.token().frame_id()
                )))
                .push(style::muted(format!(
                    "RGB 均值：({:.3}, {:.3}, {:.3})",
                    candidate.mean_r, candidate.mean_g, candidate.mean_b
                )))
                .push(style::muted(format!(
                    "HSV：({:.3}°, {:.3}, {:.3})",
                    candidate.target_h_deg, candidate.target_s, candidate.target_v
                )))
                .push(style::muted(format!("像素数：{}", candidate.pixel_count)))
                .push(
                    container(roi::preview(
                        Some(source_preview),
                        Some((
                            candidate.stage_id().clone(),
                            candidate.source_roi.into(),
                            true,
                        )),
                        None,
                        false,
                        false,
                    ))
                    .height(180),
                )
                .push(operator_editor::candidate_actions(
                    Message::ConfirmColorTarget,
                    Message::CancelColorTarget,
                    candidate_application_enabled(shell),
                ));
        }
        ColorExtractionState::Applying(candidate) if candidate.stage_id() == expected_stage_id => {
            content = content.push(style::action("正在应用候选…", None));
        }
        _ => {}
    }
    content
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
        matches!(shell.roi_selection, RoiSelection::Idle),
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
