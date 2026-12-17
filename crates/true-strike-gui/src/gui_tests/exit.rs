use super::*;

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
        edit_error: Some(EditError {
            target: ErrorTarget::Stage {
                channel_index: 0,
                index: 0,
                area: StageErrorArea::DisplayName,
            },
            message: "old name error".into(),
        }),
        ..Shell::default()
    };
    let _ = update(&mut shell, Message::Exit);
    let _ = update(
        &mut shell,
        Message::Entered(1, EnterProductionModeResponse::ShuttingDown),
    );

    assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    assert!(shell.candidate_path.is_none());
    assert!(!shell.dialog_open);
    assert!(!shell.command_in_flight);
    assert!(shell.notice.is_none());
    assert!(shell.edit_form.is_none());
    assert!(shell.edit_error.is_none());
    assert!(shell.previews.is_empty());
    assert!(shell.presentation.is_none());
}

#[test]
fn normal_shutdown_waits_for_shutdown_completed_before_exit() {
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
