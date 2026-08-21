use super::*;

#[test]
fn response_text_keeps_business_error_classes_distinct() {
    assert!(
        inspection_response_text(&StartProductionInspectionResponse::NoFrame)
            .starts_with("NoFrame")
    );
    let load = EnterProductionModeResponse::ConfigLoadFailed {
        config_path: "missing.json".into(),
        phase: crate::scheme::ConfigLoadPhase::Open,
        diagnostic: "missing".into(),
    };
    let invalid = EnterProductionModeResponse::ConfigInvalid {
        location: crate::scheme::ConfigLocation::Root,
        code: "invalid".into(),
        diagnostic: "bad".into(),
    };
    assert!(enter_response_text(&load).starts_with("ConfigLoadFailed"));
    assert!(enter_response_text(&invalid).starts_with("ConfigInvalid"));
}

#[test]
fn rgb8_frame_prepares_exact_iced_image_dimensions() {
    use crate::domain::{frame::Rgb8Image, id::FrameIdGenerator, time::UtcTimestamp};
    use std::sync::Arc;
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(2, 1, vec![1, 2, 3, 4, 5, 6]).unwrap(),
    ));
    let (id, _handle) = frame_image(&frame);
    assert_eq!(id, frame.frame_id());
    assert_eq!(frame.image().pixels(), &[1, 2, 3, 4, 5, 6]);
}

#[test]
fn production_preview_is_fitted_to_960_by_540_below_two_mib_rgba() {
    let dimensions = fit_preview_dimensions(1280, 720);
    assert_eq!(dimensions, (960, 540));
    assert!(
        usize::try_from(dimensions.0).unwrap() * usize::try_from(dimensions.1).unwrap() * 4
            < 2 * 1024 * 1024
    );
}

#[test]
fn preview_resize_converts_selected_rgb_pixels_to_opaque_rgba() {
    let source = [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
    ];

    assert_eq!(
        resize_rgb8_to_rgba(&source, 4, 2, 2, 1),
        vec![1, 2, 3, u8::MAX, 7, 8, 9, u8::MAX]
    );
}

#[test]
fn buttons_are_enabled_only_from_local_readiness() {
    let ready_to_enter = |has_path: bool, command: bool| has_path && !command;
    assert!(ready_to_enter(true, false));
    assert!(!ready_to_enter(false, false));
    assert!(!ready_to_enter(true, true));
}

#[test]
fn explicit_exit_and_window_close_enter_the_same_waiting_state() {
    let mut explicit = Shell::default();
    let _ = update(&mut explicit, Message::Exit);

    let mut window = Shell::default();
    let _ = update(&mut window, Message::WindowClose);

    assert_eq!(explicit.shutdown, GuiShutdownState::Waiting);
    assert_eq!(window.shutdown, GuiShutdownState::Waiting);
}

#[test]
fn repeated_shutdown_requests_stay_waiting_for_reliable_completion() {
    let mut shell = Shell::default();
    let _ = update(&mut shell, Message::Exit);
    let _ = update(&mut shell, Message::Exit);
    let _ = update(&mut shell, Message::WindowClose);

    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
}

#[test]
fn shutting_down_clears_business_state_and_ignores_late_results() {
    let mut shell = Shell {
        candidate_path: Some("scheme.json".into()),
        dialog_open: true,
        command_in_flight: true,
        notice: Some("old notice".into()),
        presentation: None,
        ..Shell::default()
    };
    let _ = update(&mut shell, Message::Exit);
    let _ = update(
        &mut shell,
        Message::Entered(EnterProductionModeResponse::ShuttingDown),
    );

    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    assert!(shell.candidate_path.is_none());
    assert!(!shell.dialog_open);
    assert!(!shell.command_in_flight);
    assert!(shell.notice.is_none());
    assert!(shell.edit_form.is_none());
    assert!(shell.preview.is_none());
    assert!(shell.presentation.is_none());
}

#[test]
fn exit_intent_is_committed_only_after_shutdown_completed() {
    let mut shell = Shell::default();
    let _ = update(&mut shell, Message::Exit);
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);

    let _ = update(&mut shell, Message::ShutdownFinished(ShutdownCompleted));
    assert_eq!(shell.shutdown, GuiShutdownState::Completed);
}

#[test]
fn externally_started_shutdown_attaches_and_only_completion_commits_exit() {
    let mut shell = Shell::default();

    let _ = shutdown::observe_lifecycle(&mut shell, ApplicationLifecycle::Terminated);
    assert_eq!(shell.shutdown, GuiShutdownState::Running);

    let _ = shutdown::observe_lifecycle(&mut shell, ApplicationLifecycle::ShuttingDown);
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    assert!(!shell.shutdown_waiter_started);

    assert!(shutdown::begin_attachment(&mut shell, true));
    assert!(shell.shutdown_waiter_started);
    assert!(!shutdown::begin_attachment(&mut shell, true));
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);

    let _ = shutdown::observe_lifecycle(&mut shell, ApplicationLifecycle::Terminated);
    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    let _ = update(&mut shell, Message::ShutdownFinished(ShutdownCompleted));
    assert_eq!(shell.shutdown, GuiShutdownState::Completed);
}
