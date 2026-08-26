use std::sync::Arc;

use super::*;
use crate::{
    app_controller::message::ColorTargetCandidate,
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, ModeSessionIdGenerator},
        time::UtcTimestamp,
    },
    scheme::NormalizedRoi,
};

fn candidate() -> ColorTargetCandidate {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
    ));
    ColorTargetCandidate {
        mode_session_id: ModeSessionIdGenerator::new().next(),
        source_draft_version: 1,
        source_frame_id: frame.frame_id(),
        source_frame: frame,
        stage_id: StageId::new("color").unwrap(),
        source_roi: NormalizedRoi {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        mean_r: 1.0,
        mean_g: 2.0,
        mean_b: 3.0,
        target_h_deg: 210.0,
        target_s: 0.5,
        target_v: 0.6,
        pixel_count: 1,
    }
}

fn cleared_extracting_shell() -> Shell {
    let mut shell = Shell {
        command_in_flight: true,
        ..Shell::default()
    };
    assert!(
        shell
            .color_extraction
            .begin(StageId::new("color").unwrap(), 1)
    );
    shell.color_extraction = ColorExtractionState::Idle;
    shell
}

fn assert_late_response_unlocks(response: ExtractColorTargetResponse) {
    let mut shell = cleared_extracting_shell();
    let _ = update(&mut shell, Message::ColorTargetExtracted(response));
    assert!(!shell.command_in_flight);
    assert!(matches!(shell.color_extraction, ColorExtractionState::Idle));
    assert!(shell.modify_observation.is_none());

    let _ = update(
        &mut shell,
        Message::EditInsertField(ColorField::TargetS, "0.75".into()),
    );
    assert_eq!(shell.insert_form.target_s, "0.75");
    assert!(!shell.command_in_flight);
    assert!(shell.modify_observation.is_none());
}

fn assert_confirm_is_blocked_without_losing_candidate(mut shell: Shell) {
    let candidate = candidate();
    let source_frame = Arc::clone(&candidate.source_frame);
    shell.color_extraction = ColorExtractionState::Candidate(candidate);

    let task = update(&mut shell, Message::ConfirmColorTarget);

    assert_eq!(task.units(), 0);
    assert!(matches!(
        &shell.color_extraction,
        ColorExtractionState::Candidate(retained)
            if Arc::ptr_eq(&retained.source_frame, &source_frame)
    ));
    assert_eq!(
        shell.notice.as_deref(),
        Some("有其他命令正在处理，请稍后再应用候选")
    );
}

#[test]
fn confirm_candidate_is_blocked_while_command_is_in_flight() {
    assert_confirm_is_blocked_without_losing_candidate(Shell {
        command_in_flight: true,
        ..Shell::default()
    });
}

#[test]
fn confirm_candidate_is_blocked_while_modify_observation_is_in_flight() {
    assert_confirm_is_blocked_without_losing_candidate(Shell {
        modify_observation: Some(ModifyObservation::start()),
        ..Shell::default()
    });
}

#[test]
fn late_candidate_after_local_cleanup_is_dropped_and_unlocks_edits() {
    let candidate = candidate();
    let weak_frame = Arc::downgrade(&candidate.source_frame);
    assert_late_response_unlocks(ExtractColorTargetResponse::Candidate(candidate));
    assert!(weak_frame.upgrade().is_none());
}

#[test]
fn late_failure_after_local_cleanup_unlocks_edits_without_retry_or_mutation() {
    assert_late_response_unlocks(ExtractColorTargetResponse::NoFrame);
}
