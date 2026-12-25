use super::*;

/// Only the acknowledged unit is clean. In particular a move/enable operation
/// owns no text fields, and confirming an existing candidate is not a submit
/// of the matching parameters.
pub(super) fn committed(request: &EditRequest) -> Option<Unit> {
    use EditRequest::*;
    match request {
        SetName(_) => Some(Name),
        SetDecisionRule(_) => Some(Decision),
        SetChannelDisplayName { channel_id, .. } => Some(Channel(channel_id.clone())),
        InsertChannel { .. } => Some(NewChannel),
        SetStageDisplayName { stage_id, .. } => Some(StageName(stage_id.clone())),
        UpdateColor { stage_id, .. } | UpdateShape { stage_id, .. } => {
            Some(Parameters(stage_id.clone()))
        }
        InsertColor { .. } => Some(NewStage),
        ConfirmShape { token, .. } if token.stage_id().is_none() => Some(NewStage),
        _ => None,
    }
}

pub(in crate::gui) fn sync(shell: &mut Shell, success: bool) {
    let request = shell.workspace.submitting.take().filter(|_| success);
    let Some(screen) = screen(shell) else { return };
    if !success
        && shell
            .workspace
            .baseline
            .as_ref()
            .is_some_and(|b| b.draft_version == screen.draft.draft_version)
    {
        return;
    }
    let draft = screen.draft.clone();
    if shell
        .workspace
        .pending
        .as_ref()
        .is_some_and(|pending| !pending.target.valid(shell))
    {
        shell.workspace.pending = None;
        shell.notice = Some("目标已不存在，请重新选择".into());
    }
    if shell
        .workspace
        .live
        .as_ref()
        .is_some_and(|id| channel_name(&draft, id).is_none())
    {
        shell.workspace.live = None;
    }
    let mut keep = dirty(shell);
    if let Some(unit) = request.as_ref().and_then(committed) {
        keep.retain(|u| *u != unit)
    }
    let keep_channel = keep.iter().any(|u| matches!(u, Channel(_)));
    let old = shell.workspace.baseline.replace(draft.clone());
    let mut conflicts = vec![];
    let mut next = EditFormState::from_snapshot(&draft, shell.edit_channel.as_ref());
    let mut local_shape = None;
    if let (Some(old), Some(local)) = (old, shell.edit_form.as_ref()) {
        let base = EditFormState::from_snapshot(&old, shell.edit_channel.as_ref());
        for unit in keep {
            let changed = match &unit {
                Name => {
                    let changed = base.name != next.name;
                    next.name.clone_from(&local.name);
                    changed
                }
                Decision => {
                    let changed = base.decision_rule != next.decision_rule;
                    next.decision_rule.clone_from(&local.decision_rule);
                    changed
                }
                Channel(id) => channel_name(&old, id) != channel_name(&draft, id),
                NewStage => shell
                    .edit_channel
                    .as_ref()
                    .is_some_and(|id| channel_name(&draft, id).is_none()),
                StageName(id) | Parameters(id) => {
                    let Some(from) = local.stages.iter().find(|s| &s.stage_id == id) else {
                        continue;
                    };
                    let before = base.stages.iter().find(|s| &s.stage_id == id);
                    let Some(to) = next.stages.iter_mut().find(|s| &s.stage_id == id) else {
                        // Retain the orphan for review, but never submit it to a
                        // replacement object that happens to reuse its ID.
                        next.stages.push(from.clone());
                        conflicts.push(unit);
                        continue;
                    };
                    if matches!(unit, StageName(_)) {
                        let changed = before.is_none_or(|b| b.display_name != to.display_name);
                        to.display_name.clone_from(&from.display_name);
                        changed
                    } else if let Some(mut color) = from.parameters.clone() {
                        let changed = before.is_none_or(|b| b.parameters != to.parameters);
                        let confirmed = matches!(
                            &request,
                            Some(EditRequest::ConfirmColor { token, .. }) if token.stage_id() == Some(id)
                        );
                        if confirmed
                            && let Some(updated) = &to.parameters
                            && let Some(original) = before.and_then(|b| b.parameters.as_ref())
                        {
                            if color.target_h_deg == original.target_h_deg {
                                color.target_h_deg.clone_from(&updated.target_h_deg)
                            }
                            if color.target_s == original.target_s {
                                color.target_s.clone_from(&updated.target_s)
                            }
                            if color.target_v == original.target_v {
                                color.target_v.clone_from(&updated.target_v)
                            }
                        }
                        to.parameters = Some(color);
                        changed && !confirmed
                    } else {
                        let mut form = shell.shape_form.clone();
                        let confirmed = matches!(
                            &request,
                            Some(EditRequest::ConfirmShape { stage_id, .. }) if stage_id == id
                        );
                        if confirmed
                            && let Some(updated) = shape(&draft, id)
                            && let Some(original) = shape(&old, id)
                        {
                            if form.search_roi_x == original.search_roi_x {
                                form.search_roi_x = updated.search_roi_x;
                            }
                            if form.search_roi_y == original.search_roi_y {
                                form.search_roi_y = updated.search_roi_y;
                            }
                            if form.search_roi_width == original.search_roi_width {
                                form.search_roi_width = updated.search_roi_width;
                            }
                            if form.search_roi_height == original.search_roi_height {
                                form.search_roi_height = updated.search_roi_height;
                            }
                            if form.preprocessing == original.preprocessing {
                                form.preprocessing = updated.preprocessing;
                            }
                        }
                        local_shape = Some(form);
                        !confirmed && shape(&old, id) != shape(&draft, id)
                    }
                }
                _ => false,
            };
            if changed || shell.workspace.conflicts.contains(&unit) {
                conflicts.push(unit)
            }
        }
    }
    if let Some(id) = &shell.edit_channel {
        if let Some(name) = channel_name(&draft, id) {
            if !keep_channel {
                shell.channel_form.rename = name.into()
            }
        } else if conflicts
            .iter()
            .all(|u| !u.stage() && !matches!(u, Channel(_)))
        {
            shell.edit_channel = None;
            shell.channel_form.rename.clear();
            channels::reset_target(shell);
        }
    }
    shell.workspace.conflicts = conflicts;
    shell.edit_form = Some(next);
    if matches!(request, Some(EditRequest::InsertChannel { .. }))
        && let Some(id) = shell.channel_form.pending_insert.take()
    {
        shell.channel_form.id.clear();
        shell.channel_form.name.clear();
        shell.workspace.new_channel = false;
        channels::select(shell, id);
    }
    if success {
        if request.is_none() || request.as_ref().and_then(committed) == Some(NewStage) {
            update::complete_pending_insert(shell);
        }
        shell.color_extraction.finish_apply();
    }
    let runtime = shell.started.as_ref().unwrap();
    if !shell.workspace.conflicts.iter().any(Unit::stage) {
        shell
            .stage_selection
            .reconcile(&runtime.snapshot.screen, shell.edit_channel.as_ref());
    }
    if let Screen::Edit(screen) = &runtime.snapshot.screen
        && shell.new_stage_editor == Some(Kind::ShapeTemplateMatch)
        && shell.shape_authoring.is_idle()
    {
        shell
            .shape_authoring
            .begin_new_roi(screen.mode_session_id, draft.draft_version, false);
    }
    refresh::sync_selected_shape(shell);
    if let Some(form) = local_shape {
        shell.shape_form = form;
    }
}
