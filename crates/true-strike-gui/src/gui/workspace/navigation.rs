use super::*;
use channels::Action as ChannelAction;

#[derive(Clone)]
pub(in crate::gui) enum Action {
    ToggleSection(stage_panel::Section),
    ViewCandidate(bool),
    ViewTest(InspectionId, ChannelId),
    Details(bool),
    Review(bool),
    NewStage,
    NewChannel,
    Live(ChannelId),
    Process,
    Discard,
    Cancel,
    Continue,
    ConfirmDelete,
    ResetConflicts,
}
#[derive(Clone)]
pub(super) enum Target {
    Channel(ChannelId),
    Stage(StageId),
    InsertChannel,
    NewStage,
    NewChannel,
    Operator(crate::domain::id::OperatorId),
    RemoveStage(StageId),
    RemoveChannel(ChannelId),
    Leave(leave::LeaveIntent),
}
use Target as T;
impl Target {
    pub(super) fn label(&self) -> String {
        match self {
            T::Channel(id) => format!("切换通道 · {}", id.as_str()),
            T::Stage(id) => format!("切换阶段 · {}", id.as_str()),
            T::InsertChannel => "添加通道".into(),
            T::NewStage => "新建阶段".into(),
            T::NewChannel => "新建通道".into(),
            T::Operator(id) => format!("新建阶段 · {}", id.as_str()),
            T::RemoveStage(id) => format!("移除阶段 · {}", id.as_str()),
            T::RemoveChannel(id) => format!("删除通道 · {}", id.as_str()),
            T::Leave(leave::LeaveIntent::ReturnHome) => "返回主页".into(),
            T::Leave(_) => "关闭窗口".into(),
        }
    }
    fn affected(&self, shell: &Shell, unit: &Unit) -> bool {
        match self {
            T::Leave(_) => true,
            T::InsertChannel if shell.devices.pairing.is_some() => false,
            T::Channel(_) | T::InsertChannel | T::NewChannel => {
                unit.stage() || matches!(unit, Channel(_))
            }
            T::RemoveChannel(id) => {
                shell.edit_channel.as_ref() == Some(id)
                    && (unit.stage() || matches!(unit, Channel(_)))
            }
            T::RemoveStage(id) => {
                shell.stage_selection.selected() == Some(id)
                    && shell.new_stage_editor.is_none()
                    && unit.stage()
            }
            T::Stage(_) | T::Operator(_) | T::NewStage => unit.stage(),
        }
    }
    pub(super) fn valid(&self, shell: &Shell) -> bool {
        let Some(screen) = screen(shell) else {
            return false;
        };
        match self {
            T::Channel(id) | T::RemoveChannel(id) => channel_name(&screen.draft, id).is_some(),
            T::Stage(id) | T::RemoveStage(id) => {
                edit::stages(&screen.draft, shell.edit_channel.as_ref())
                    .iter()
                    .any(|s| &s.stage_id == id)
            }
            T::NewStage | T::Operator(_) => shell
                .edit_channel
                .as_ref()
                .is_some_and(|id| channel_name(&screen.draft, id).is_some()),
            _ => true,
        }
    }
}
#[derive(PartialEq)]
pub(super) enum Phase {
    Delete,
    Prompt,
    Processing,
}
pub(super) struct Pending {
    pub target: Target,
    pub phase: Phase,
    generation: u64,
}
impl Pending {
    pub fn affected(&self, shell: &Shell) -> Vec<Unit> {
        dirty(shell)
            .into_iter()
            .filter(|u| self.target.affected(shell, u))
            .collect()
    }
}

fn request(shell: &mut Shell, target: Target) -> bool {
    if operator_editor::editor_locked(shell) || shell.leave_state.is_some() {
        shell.notice = Some("操作尚未完成，请等待完成后重试。".into());
        return true;
    }
    if let Some(pending) = &shell.workspace.pending {
        // During exit processing an insert may itself be an outstanding
        // submission. Never allow it to displace another dirty form.
        if pending.phase == Phase::Processing
            && matches!(pending.target, T::Leave(_))
            && matches!(target, T::InsertChannel | T::Operator(_))
            && !dirty(shell).iter().any(|u| target.affected(shell, u))
        {
            return false;
        }

        shell.notice = Some("请先完成或取消待处理操作".into());
        return true;
    }
    if !target.valid(shell) {
        shell.notice = Some("目标已变化，请重新选择".into());
        return true;
    }
    let phase = if matches!(target, T::RemoveChannel(_) | T::RemoveStage(_)) {
        Phase::Delete
    } else if dirty(shell).iter().any(|unit| target.affected(shell, unit)) {
        Phase::Prompt
    } else {
        return false;
    };
    shell.workspace.layout.update(layout::Message::Dismiss);
    shell.workspace.pending = Some(Pending {
        target,
        phase,
        generation: shell.workspace.generation,
    });
    true
}

pub(in crate::gui) fn guard(shell: &mut Shell, message: &Message) -> bool {
    if screen(shell).is_none() {
        return false;
    }
    if shell
        .workspace
        .pending
        .as_ref()
        .is_some_and(|p| p.phase != Phase::Processing)
        && !matches!(message, Message::Refresh | Message::ShutdownFinished(_))
    {
        return true;
    }
    if shell.modify_observation.is_some()
        && matches!(
            message,
            Message::CancelNewStage | Message::CancelShapeAuthoring | Message::CancelColorTarget
        )
    {
        return true;
    }
    let conflicts = &shell.workspace.conflicts;
    if !conflicts.is_empty()
        && match message {
            Message::SubmitMutation(request) => {
                reconcile::committed(request).is_none_or(|unit| conflicts.contains(&unit))
            }
            Message::ConfirmShapeCandidate | Message::ConfirmColorTarget | Message::InsertStage => {
                conflicts.iter().any(Unit::stage)
            }
            Message::Channel(ChannelAction::Insert) => conflicts.contains(&NewChannel),
            _ => false,
        }
    {
        shell.workspace.review = true;
        return true;
    }
    let target = match message {
        Message::ReturnHome => T::Leave(leave::LeaveIntent::ReturnHome),
        Message::Exit | Message::WindowClose => T::Leave(leave::LeaveIntent::Shutdown),
        Message::Channel(ChannelAction::Select(id)) if shell.edit_channel.as_ref() != Some(id) => {
            T::Channel(id.clone())
        }
        Message::Channel(ChannelAction::Insert) => T::InsertChannel,
        Message::SelectNewOperator(id)
            if shell.new_stage_editor.is_some()
                && shell.selected_new_operator.as_ref() != Some(id) =>
        {
            let target = T::Operator(id.clone());
            if !request(shell, target.clone()) {
                channels::reset_target(shell);
                let _ = execute(shell, target);
            }
            return true;
        }
        Message::SelectStage(id)
            if shell.stage_selection.selected() != Some(id)
                || shell.new_stage_editor.is_some()
                || shell.workspace.new_stage =>
        {
            T::Stage(id.clone())
        }
        Message::AddSelectedOperator if shell.new_stage_editor.is_none() => {
            let Some(id) = shell.selected_new_operator.clone() else {
                return false;
            };
            T::Operator(id)
        }
        Message::SubmitMutation(EditRequest::RemoveChannel(id)) => T::RemoveChannel(id.clone()),
        Message::SubmitMutation(EditRequest::RemoveStage(id)) => T::RemoveStage(id.clone()),
        _ => return false,
    };
    request(shell, target)
}

fn discard(shell: &mut Shell, units: &[Unit]) -> Task<Message> {
    let Some(base) = shell.workspace.baseline.as_ref() else {
        return Task::none();
    };
    let original = EditFormState::from_snapshot(base, shell.edit_channel.as_ref());
    let Some(local) = shell.edit_form.as_mut() else {
        return Task::none();
    };
    if units.contains(&Name) {
        local.name = original.name;
    }
    if units.contains(&Decision) {
        local.decision_rule = original.decision_rule;
        shell.selected_expression_path.clear();
    }
    if units.contains(&NewChannel) {
        shell.channel_form.id.clear();
        shell.channel_form.name.clear();
    }
    if units.iter().any(|u| matches!(u, Channel(_))) {
        shell.channel_form.rename = shell
            .edit_channel
            .as_ref()
            .and_then(|id| channel_name(base, id))
            .unwrap_or_default()
            .into();
    }
    shell.workspace.conflicts.retain(|u| !units.contains(u));
    // Conflict recovery must not erase a sibling's independent edit.
    for unit in units {
        let (StageName(id) | Parameters(id)) = unit else {
            continue;
        };
        let Some(previous) = original.stages.iter().find(|s| &s.stage_id == id) else {
            local.stages.retain(|s| &s.stage_id != id);
            continue;
        };
        if let Some(stage) = local.stages.iter_mut().find(|s| &s.stage_id == id) {
            if matches!(unit, StageName(_)) {
                stage.display_name.clone_from(&previous.display_name)
            } else {
                stage.parameters.clone_from(&previous.parameters);
                if let Some(form) = shape(base, id) {
                    shell.shape_form = form;
                }
            }
        }
    }
    if shell
        .edit_channel
        .as_ref()
        .is_some_and(|id| channel_name(base, id).is_none())
        && shell
            .workspace
            .conflicts
            .iter()
            .all(|u| !u.stage() && !matches!(u, Channel(_)))
    {
        shell.edit_channel = None;
        shell.stage_selection.clear();
    }
    if units.contains(&NewStage) || units.contains(&Candidate) {
        let token = shell
            .shape_authoring
            .candidate()
            .map(|c| c.token().clone())
            .or_else(|| {
                shell
                    .color_extraction
                    .candidate()
                    .map(|c| c.token().clone())
            });
        channels::reset_target(shell);
        refresh::sync_selected_shape(shell);
        return update::cancel_candidate_task(shell, token);
    }
    Task::none()
}
fn execute(shell: &mut Shell, target: Target) -> Task<Message> {
    match target {
        T::Leave(intent) => return leave::request(shell, intent),
        T::Channel(id) => channels::select(shell, id),
        T::Stage(id) => return update::update(shell, Message::SelectStage(id)),
        T::InsertChannel => return channels::update(shell, ChannelAction::Insert),
        T::RemoveStage(id) => return update::submit_delete(shell, EditRequest::RemoveStage(id)),
        T::RemoveChannel(id) => {
            return update::submit_delete(shell, EditRequest::RemoveChannel(id));
        }
        T::Operator(id) => {
            if shell.new_stage_editor.is_some() {
                channels::reset_target(shell);
            }
            shell.workspace.new_stage = true;
            shell.selected_new_operator = Some(id);
            return update::update(shell, Message::AddSelectedOperator);
        }
        T::NewStage => {
            channels::reset_target(shell);
            shell.workspace.new_stage = true;
            shell.workspace.generation += 1;
            shell
                .workspace
                .layout
                .update(layout::Message::OpenBase(layout::Panel::Stages));
        }
        T::NewChannel => {
            channels::reset_target(shell);
            shell.edit_channel = None;
            shell.channel_form.rename.clear();
            if let Some(form) = &mut shell.edit_form {
                form.stages.clear()
            }
            shell.stage_selection.clear();
            shell.workspace.new_channel = true;
            shell.workspace.generation += 1;
            shell
                .workspace
                .layout
                .update(layout::Message::OpenBase(layout::Panel::Channels));
        }
    }
    Task::none()
}

pub(in crate::gui) fn handle(shell: &mut Shell, action: Action) -> Task<Message> {
    use Action::*;
    match action {
        ToggleSection(section) => {
            let sections = &mut shell.workspace.stage_sections;
            if sections.contains(&section) {
                sections.retain(|s| *s != section);
            } else {
                sections.push(section);
            }
        }
        ViewCandidate(true) => {
            if shell.color_extraction.candidate().is_some()
                || shell.shape_authoring.candidate().is_some()
            {
                observation::show(shell, observation::Source::Candidate);
            }
        }
        ViewCandidate(false) => observation::show(shell, observation::Source::Live),
        ViewTest(inspection, channel) => {
            let image = screen(shell)
                .and_then(|s| s.presentation.as_deref())
                .filter(|p| p.metadata().inspection_id() == inspection)
                .and_then(|p| frames::PinnedImage::new(p, &channel));
            if let Some(image) = image {
                shell.workspace.test_image = Some(image);
                observation::show(shell, observation::Source::Test);
            }
        }
        Details(open) => shell.workspace.details = open,
        Review(open) => shell.workspace.review = open,
        Live(id) => {
            shell.workspace.source = observation::Source::Live;
            shell.workspace.live = Some(id);
            shell.roi_selection.cancel();
        }
        Action::NewStage | Action::NewChannel => {
            let target = if matches!(action, Action::NewStage) {
                T::NewStage
            } else {
                T::NewChannel
            };
            if !request(shell, target.clone()) {
                return execute(shell, target);
            }
        }
        Cancel => shell.workspace.pending = None,
        ResetConflicts if !operator_editor::editor_locked(shell) => {
            let units = shell.workspace.conflicts.clone();
            shell.workspace.review = false;
            let task = discard(shell, &units);
            if let Some(runtime) = &shell.started {
                shell
                    .stage_selection
                    .reconcile(&runtime.snapshot.screen, shell.edit_channel.as_ref());
            }
            refresh::sync_selected_shape(shell);
            return task;
        }
        Process => {
            if let Some(pending) = &mut shell.workspace.pending
                && pending.phase == Phase::Prompt
            {
                pending.phase = Phase::Processing;
            }
        }
        ConfirmDelete | Continue | Discard if !operator_editor::editor_locked(shell) => {
            let Some(mut pending) = shell.workspace.pending.take() else {
                return Task::none();
            };
            if !pending.target.valid(shell)
                || (!matches!(pending.target, T::Leave(_))
                    && pending.generation != shell.workspace.generation)
            {
                shell.notice = Some("编辑对象已变化，请重新核对操作".into());
                return Task::none();
            }
            let units = pending.affected(shell);
            if !matches!(
                (&pending.phase, &action),
                (Phase::Delete, ConfirmDelete)
                    | (Phase::Processing, Continue)
                    | (Phase::Prompt, Discard)
            ) {
                shell.workspace.pending = Some(pending);
                return Task::none();
            }
            if !units.is_empty() && !matches!(action, Discard) {
                shell.workspace.layout.update(layout::Message::Dismiss);
                pending.phase = Phase::Prompt;
                shell.workspace.pending = Some(pending);
                return Task::none();
            }
            let cleanup = if units.is_empty() {
                Task::none()
            } else {
                discard(shell, &units)
            };
            return Task::batch([cleanup, execute(shell, pending.target)]);
        }
        _ => {}
    }
    Task::none()
}
