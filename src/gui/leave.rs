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
    if shell.leave_state.is_some() || shell.modify_observation.is_some() {
        return Task::none();
    }
    if shell.command_in_flight && shell.unsaved_changes {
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
    shell.command_in_flight = true;
    let client = runtime.client.clone();
    Task::perform(async move { client.save_draft().await }, Message::Saved)
}

pub fn discard_and_continue(shell: &mut Shell) -> Task<Message> {
    let Some(LeaveState::Confirming(intent)) = shell.leave_state.take() else {
        return Task::none();
    };
    shell.unsaved_changes = false;
    commit(shell, intent)
}

pub fn cancel(shell: &mut Shell) {
    if matches!(shell.leave_state, Some(LeaveState::Confirming(_))) {
        shell.leave_state = None;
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
