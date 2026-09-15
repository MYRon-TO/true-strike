use super::*;

pub(super) fn allows_message(state: GuiShutdownState, message: &Message) -> bool {
    state != GuiShutdownState::Waiting
        || matches!(
            message,
            Message::Started(_)
                | Message::Refresh
                | Message::Exit
                | Message::WindowClose
                | Message::ShutdownFinished(_)
        )
}

pub(super) fn request(shell: &mut Shell) -> Task<Message> {
    shell.shutdown = GuiShutdownState::Waiting;
    clear_business_state(shell);
    attach(shell)
}

pub(super) fn observe_lifecycle(
    shell: &mut Shell,
    lifecycle: ApplicationLifecycle,
) -> Task<Message> {
    if lifecycle != ApplicationLifecycle::ShuttingDown {
        return Task::none();
    }
    shell.shutdown = GuiShutdownState::Waiting;
    clear_business_state(shell);
    attach(shell)
}

pub(super) fn attach(shell: &mut Shell) -> Task<Message> {
    if !begin_attachment(shell, shell.started.is_some()) {
        return Task::none();
    }
    let client = shell
        .started
        .as_ref()
        .expect("shutdown attachment requires a started runtime")
        .client
        .clone();
    Task::perform(
        async move { client.shutdown().await },
        Message::ShutdownFinished,
    )
}

pub(super) fn begin_attachment(shell: &mut Shell, runtime_available: bool) -> bool {
    if shell.shutdown_waiter_started || !runtime_available {
        return false;
    }
    shell.shutdown_waiter_started = true;
    true
}

pub(super) fn clear_business_state(shell: &mut Shell) {
    shell.candidate_path = None;
    update::update_session::clear_home_camera(shell);
    shell.dialog_open = false;
    shell.command_in_flight = false;
    shell.modify_observation = None;
    shell.edit_form = None;
    shell.edit_error = None;
    shell.insert_form = ColorMeanMatchForm::default();
    shell.new_stage_editor = None;
    shell.selected_new_operator = None;
    shell.pending_insert_stage_id = None;
    shell.selected_expression_path.clear();
    shell.stage_selection.clear();
    shell.color_extraction = ColorExtractionState::Idle;
    shell.shape_authoring.clear();
    shell.shape_form = ShapeTemplateMatchForm::default();
    shell.shape_display_name = operator_editor::OperatorEditorKind::ShapeTemplateMatch
        .default_display_name()
        .into();
    shell.shape_form_provenance = None;
    shell.roi_selection.cancel();
    shell.unsaved_changes = false;
    shell.edit_session_id = None;
    shell.leave_state = None;
    shell.notice = None;
    shell.preview_slot.refresh(None);
    shell.preview = None;
    shell.presentation = None;
    shell.result_flash.clear();
}
