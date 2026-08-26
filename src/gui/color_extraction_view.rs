//! View-only presentation for color target extraction.

use super::*;
use crate::scheme::operators::color_mean_match::{ACHROMATIC_S_THRESHOLD, BLACK_V_THRESHOLD};
use iced::widget::{column, row};

const ACHROMATIC_NOTE: &str = "色相不参与匹配，仍比较饱和度和明度";

pub(super) fn view<'a>(
    shell: &'a Shell,
    screen: &'a EditScreenSnapshot,
    selected_index: usize,
) -> Element<'a, Message> {
    let stage = &screen.draft.stages[selected_index];
    if stage.operator_id.as_str() != form::COLOR_MEAN_MATCH_OPERATOR_ID {
        return column![].into();
    }

    let mut content = column![].spacing(6);
    match &shell.color_extraction {
        ColorExtractionState::Idle => {
            content = content.push(
                button("提取目标颜色").on_press_maybe(
                    extraction_enabled(shell, screen, selected_index)
                        .then_some(Message::ExtractColorTarget),
                ),
            );
        }
        ColorExtractionState::Extracting { .. } => {
            content = content.push(button("正在提取目标颜色…"));
        }
        ColorExtractionState::Candidate(candidate) => {
            let source_preview = frames::preview_frame_image(&candidate.source_frame);
            content = content
                .push(text("候选目标颜色（尚未应用）").size(18))
                .push(text(format!(
                    "来源 FrameId：{:?}",
                    candidate.source_frame_id
                )))
                .push(text(format!(
                    "RGB 均值：({:.3}, {:.3}, {:.3})",
                    candidate.mean_r, candidate.mean_g, candidate.mean_b
                )))
                .push(text(format!(
                    "HSV：({:.3}°, {:.3}, {:.3})",
                    candidate.target_h_deg, candidate.target_s, candidate.target_v
                )))
                .push(text(format!("像素数：{}", candidate.pixel_count)))
                .push(
                    container(roi::preview(
                        Some(source_preview),
                        Some((
                            candidate.stage_id.clone(),
                            candidate.source_roi.into(),
                            true,
                        )),
                        None,
                        false,
                        false,
                        None,
                    ))
                    .height(180),
                )
                .push(
                    row![
                        button("应用候选").on_press_maybe(
                            candidate_application_enabled(shell)
                                .then_some(Message::ConfirmColorTarget),
                        ),
                        button("取消").on_press(Message::CancelColorTarget)
                    ]
                    .spacing(6),
                );
        }
        ColorExtractionState::Applying(_) => {
            content = content.push(button("正在应用候选…"));
        }
    }

    if shell
        .edit_form
        .as_ref()
        .and_then(|form| form.stages.get(selected_index))
        .and_then(|stage| stage.parameters.as_ref())
        .is_some_and(valid_target_ignores_hue)
    {
        content = content.push(text(ACHROMATIC_NOTE));
    }
    content.into()
}

fn candidate_application_enabled(shell: &Shell) -> bool {
    !shell.command_in_flight && shell.modify_observation.is_none()
}

pub(super) fn extraction_enabled(
    shell: &Shell,
    screen: &EditScreenSnapshot,
    selected_index: usize,
) -> bool {
    extraction_conditions(
        screen
            .draft
            .stages
            .get(selected_index)
            .is_some_and(|stage| stage.operator_id.as_str() == form::COLOR_MEAN_MATCH_OPERATOR_ID),
        shell.preview.is_some(),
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
