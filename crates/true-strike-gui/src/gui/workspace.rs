//! Edit-session local inputs. The baseline only advances after the corresponding
//! reliable response AND snapshot; it is never read by a controller command.
use super::*;
use crate::app_controller::snapshot::DraftConfigSnapshot;
use operator_editor::OperatorEditorKind as Kind;
mod navigation;
mod reconcile;
mod view;
pub(super) use navigation::{Action, guard, handle};
pub(super) use reconcile::sync;
pub(super) use view::view;

#[derive(Default)]
pub(super) struct State {
    pub layout: layout::State,
    touch: bool,
    pub live: Option<ChannelId>,
    pub new_stage: bool,
    pub new_channel: bool,
    pub details: bool,
    pub review: bool,
    baseline: Option<DraftConfigSnapshot>,
    pub submitting: Option<EditRequest>,
    pub conflicts: Vec<Unit>,
    pending: Option<navigation::Pending>,
    pub generation: u64,
    pub authoring_serial: u64,
    pub candidate_expired: bool,
    pub stage_sections: Vec<stage_panel::Section>,
    pub source: observation::Source,
    pub test_image: Option<frames::PinnedImage>,
    pub extraction_note: Option<String>,
}

impl State {
    pub(super) fn close_candidate(&mut self) {
        if self.source == observation::Source::Candidate {
            self.source = observation::Source::Live;
        }
    }
    pub(super) fn processing(&self) -> bool {
        self.pending.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Unit {
    Name,
    Decision,
    Channel(ChannelId),
    NewChannel,
    StageName(StageId),
    Parameters(StageId),
    NewStage,
    Candidate,
}
use Unit::*;
impl Unit {
    fn stage(&self) -> bool {
        matches!(self, StageName(_) | Parameters(_) | NewStage | Candidate)
    }
    fn label(&self, shell: &Shell) -> String {
        let channel = shell.edit_channel.as_ref().map_or("—", ChannelId::as_str);
        match self {
            Name => "方案详情 · 名称".into(),
            Decision => "判定 · 整件规则".into(),
            Channel(id) => format!("通道 · {} 展示名", id.as_str()),
            NewChannel => format!("通道 · 新建 {}", shell.channel_form.id),
            StageName(id) => format!("阶段 · {channel} › {} 名称", id.as_str()),
            Parameters(id) => format!("阶段 · {channel} › {} 参数", id.as_str()),
            NewStage => format!("阶段 · {channel} › 新建阶段"),
            Candidate => format!(
                "阶段 · {channel} › {} 候选待确认",
                if shell.new_stage_editor.is_some() {
                    "新建阶段"
                } else {
                    shell
                        .stage_selection
                        .selected()
                        .map_or("—", StageId::as_str)
                }
            ),
        }
    }
}

pub(super) fn screen(shell: &Shell) -> Option<&EditScreenSnapshot> {
    color_extraction::edit_screen(&shell.started.as_ref()?.snapshot.screen)
}
fn shape(draft: &DraftConfigSnapshot, id: &StageId) -> Option<ShapeTemplateMatchForm> {
    match draft.editors.get(id)? {
        EditorValues::Shape(values, _) => Some(ShapeTemplateMatchForm::from_values(values)),
        _ => None,
    }
}
fn channel_name<'a>(draft: &'a DraftConfigSnapshot, id: &ChannelId) -> Option<&'a str> {
    draft
        .channels
        .iter()
        .find(|c| &c.channel_id == id)
        .map(|c| c.display_name.as_str())
}

pub(super) fn dirty(shell: &Shell) -> Vec<Unit> {
    let mut units = shell.workspace.conflicts.clone();
    let Some(base) = shell.workspace.baseline.as_ref() else {
        return units;
    };
    let Some(form) = &shell.edit_form else {
        return units;
    };
    let original = EditFormState::from_snapshot(base, shell.edit_channel.as_ref());
    let mut add = |unit| {
        if !units.contains(&unit) {
            units.push(unit)
        }
    };
    if form.name != original.name {
        add(Name)
    }
    if form.decision_rule != original.decision_rule {
        add(Decision)
    }
    if !shell.channel_form.id.is_empty() || !shell.channel_form.name.is_empty() {
        add(NewChannel)
    }
    if let Some(id) = &shell.edit_channel
        && channel_name(base, id).is_some_and(|s| s != shell.channel_form.rename)
    {
        add(Channel(id.clone()))
    }
    for stage in &form.stages {
        let id = &stage.stage_id;
        let Some(old) = original.stages.iter().find(|s| &s.stage_id == id) else {
            continue;
        };
        if stage.display_name != old.display_name {
            add(StageName(id.clone()))
        }
        if stage.parameters != old.parameters
            || (shell
                .shape_form_provenance
                .as_ref()
                .is_some_and(|p| &p.stage_id == id)
                && shape(base, id).is_some_and(|old| old != shell.shape_form))
        {
            add(Parameters(id.clone()))
        }
    }
    if match shell.new_stage_editor {
        Some(Kind::ColorMeanMatch) => {
            shell.insert_form != Default::default()
                || shell.insert_display_name != Kind::ColorMeanMatch.default_display_name()
        }
        Some(Kind::ShapeTemplateMatch) => {
            shell.shape_form != Default::default()
                || shell.shape_display_name != Kind::ShapeTemplateMatch.default_display_name()
        }
        None => false,
    } {
        add(NewStage)
    }
    if shell.color_extraction.candidate().is_some() || shell.shape_authoring.candidate().is_some() {
        add(Candidate)
    }
    units
}
