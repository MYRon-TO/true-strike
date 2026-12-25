//! GUI-local unsaved-change confirmation and continuation intents.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaveIntent {
    ReturnHome,
    Shutdown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaveState {
    Confirming(LeaveIntent),
    Saving(LeaveIntent),
}

pub fn request(shell: &mut Shell, intent: LeaveIntent) -> Task<Message> {
    if shell.leave_state.is_some() {
        return Task::none();
    }
    if shell.modify_observation.is_some() || (shell.command_in_flight && shell.unsaved_changes) {
        shell.notice = Some("操作尚未完成，请等待完成后重试。".into());
        return Task::none();
    }
    if shell.unsaved_changes
        && matches!(
            shell
                .started
                .as_ref()
                .map(|runtime| &runtime.snapshot.screen),
            Some(Screen::Edit(_))
        )
    {
        shell.leave_state = Some(LeaveState::Confirming(intent));
        shell.leave_save_error = None;
        shell.notice = None;
        shell.roi_selection.cancel();
        Task::none()
    } else {
        commit(shell, intent)
    }
}

pub fn save_and_continue(shell: &mut Shell) -> Task<Message> {
    let Some(LeaveState::Confirming(intent)) = shell.leave_state else {
        return Task::none();
    };
    let Some(runtime) = shell.started.as_ref() else {
        return Task::none();
    };
    shell.leave_state = Some(LeaveState::Saving(intent));
    shell.leave_save_error = None;
    shell.command_in_flight = true;
    let client = runtime.client.clone();
    let session = shell.edit_session_id;
    Task::perform(async move { client.save_draft().await }, move |response| {
        update::edit_reply(session, Message::Saved(response))
    })
}

pub fn discard_and_continue(shell: &mut Shell) -> Task<Message> {
    let Some(LeaveState::Confirming(intent)) = shell.leave_state.take() else {
        return Task::none();
    };
    shell.unsaved_changes = false;
    shell.leave_save_error = None;
    commit(shell, intent)
}

pub fn cancel(shell: &mut Shell) {
    if matches!(shell.leave_state, Some(LeaveState::Confirming(_))) {
        shell.leave_state = None;
        shell.leave_save_error = None;
    }
}

pub fn observe_save(shell: &mut Shell, response: &SaveDraftResponse) -> Option<Task<Message>> {
    shell.command_in_flight = false;
    let pending = match shell.leave_state {
        Some(LeaveState::Saving(intent)) => Some(intent),
        _ => None,
    };
    match response {
        SaveDraftResponse::DraftSaved { .. } => {
            shell.unsaved_changes = false;
            shell.leave_state = None;
            pending.map(|intent| commit(shell, intent))
        }
        _ => {
            if let Some(intent) = pending {
                shell.leave_state = Some(LeaveState::Confirming(intent));
            }
            None
        }
    }
}

pub fn commit(shell: &mut Shell, intent: LeaveIntent) -> Task<Message> {
    shell.roi_selection.cancel();
    shell.shape_authoring.clear();
    match intent {
        LeaveIntent::Shutdown => shutdown::request(shell),
        LeaveIntent::ReturnHome => {
            let Some(runtime) = shell.started.as_ref() else {
                return Task::none();
            };
            shell.command_in_flight = true;
            let client = runtime.client.clone();
            Task::perform(
                async move { client.return_home().await },
                Message::ReturnedHome,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_leave_prompts_for_retry_without_queuing_or_starting_shutdown() {
        for message in [Message::Exit, Message::WindowClose, Message::ReturnHome] {
            for modifying in [true, false] {
                let mut shell = Shell {
                    modify_observation: modifying.then(ModifyObservation::start),
                    command_in_flight: true,
                    unsaved_changes: !modifying,
                    ..Shell::default()
                };
                assert_eq!(update(&mut shell, message.clone()).units(), 0);
                assert!(shell.notice.as_deref().unwrap().contains("重试"));
                assert!(shell.leave_state.is_none());
                assert!(shell.command_in_flight);
                assert_eq!(shell.modify_observation.is_some(), modifying);
                assert_eq!(shell.unsaved_changes, !modifying);
                assert_eq!(shell.shutdown, Shell::default().shutdown);
            }
        }
    }

    #[test]
    fn failed_leave_save_outlives_toasts_and_is_cleared_on_cancel() {
        let mut shell = Shell {
            leave_state: Some(LeaveState::Saving(LeaveIntent::Shutdown)),
            command_in_flight: true,
            unsaved_changes: true,
            notice: Some("旧提示".into()),
            ..Shell::default()
        };
        let response = SaveDraftResponse::ShuttingDown;
        let error = texts::save_response_text(&response);
        assert_eq!(update(&mut shell, Message::Saved(response)).units(), 0);
        shell.reconcile_notice(None, Instant::now() + TOAST_DURATION);
        assert_eq!(shell.leave_save_error.as_ref(), Some(&error));
        assert_eq!(
            shell.leave_state,
            Some(LeaveState::Confirming(LeaveIntent::Shutdown))
        );
        cancel(&mut shell);
        assert!(shell.leave_save_error.is_none());
        assert!(shell.unsaved_changes);
    }

    #[test]
    fn cancel_only_closes_confirmation() {
        let mut shell = Shell {
            leave_state: Some(LeaveState::Confirming(LeaveIntent::ReturnHome)),
            unsaved_changes: true,
            ..Shell::default()
        };
        cancel(&mut shell);
        assert_eq!(shell.leave_state, None);
        assert!(shell.unsaved_changes);
    }

    #[test]
    fn discard_clears_unsaved_before_continuation() {
        let mut shell = Shell {
            leave_state: Some(LeaveState::Confirming(LeaveIntent::Shutdown)),
            unsaved_changes: true,
            ..Shell::default()
        };
        let _ = discard_and_continue(&mut shell);
        assert!(!shell.unsaved_changes);
        assert_eq!(shell.shutdown, GuiShutdownState::Waiting);
    }

    #[test]
    fn save_failure_preserves_unsaved_and_original_intent() {
        let mut shell = Shell {
            leave_state: Some(LeaveState::Saving(LeaveIntent::ReturnHome)),
            unsaved_changes: true,
            ..Shell::default()
        };
        let response = SaveDraftResponse::ShuttingDown;
        assert!(observe_save(&mut shell, &response).is_none());
        assert!(shell.unsaved_changes);
        assert_eq!(
            shell.leave_state,
            Some(LeaveState::Confirming(LeaveIntent::ReturnHome))
        );
    }
}
