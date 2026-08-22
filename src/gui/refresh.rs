use super::*;

pub(super) fn latest_values(shell: &mut Shell) -> Task<Message> {
    let Some(runtime) = shell.started.as_mut() else {
        return Task::none();
    };
    if runtime.snapshots.has_changed().unwrap_or(false) {
        runtime.snapshot = runtime.snapshots.borrow_and_update().clone();
        shell.stage_selection.reconcile(&runtime.snapshot.screen);
        if runtime.snapshot.lifecycle != ApplicationLifecycle::Running {
            let lifecycle = runtime.snapshot.lifecycle;
            return shutdown::observe_lifecycle(shell, lifecycle);
        }
        shell.presentation = match &runtime.snapshot.screen {
            Screen::Edit(screen) => screen
                .presentation
                .as_deref()
                .map(frames::presentation_image),
            Screen::Production(screen) => screen
                .presentation
                .as_deref()
                .map(frames::presentation_image),
            _ => None,
        };
        if let Screen::Edit(screen) = &runtime.snapshot.screen {
            if let Some(observation) = shell.modify_observation.as_mut() {
                observation.observe_snapshot(screen.draft.draft_version);
                if observation.is_complete() {
                    shell.command_in_flight = false;
                    shell.modify_observation = None;
                    shell.notice = Some("草稿修改成功".into());
                    shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
                    shell.selected_expression_path.clear();
                }
            } else if shell
                .edit_form
                .as_ref()
                .is_none_or(|form| form.source_version != screen.draft.draft_version)
            {
                shell.edit_form = Some(EditFormState::from_snapshot(&screen.draft));
                shell.selected_expression_path.clear();
            }
        } else {
            shell.edit_form = None;
            shell.selected_expression_path.clear();
        }
    }
    match shell.preview_slot.refresh(runtime.latest_frame.latest()) {
        PreviewFrameRefresh::Replaced => {
            shell.preview = shell
                .preview_slot
                .frame()
                .map(|frame| frames::preview_frame_image(frame));
        }
        PreviewFrameRefresh::Cleared => shell.preview = None,
        PreviewFrameRefresh::Reused => {}
    }
    Task::none()
}
