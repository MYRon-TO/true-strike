//! GUI-local current-stage selection and snapshot reconciliation.

use crate::{
    app_controller::snapshot::Screen,
    domain::id::{ChannelId, ModeSessionId, StageId},
};

/// A production tile owns its selection. Only stages on that channel are eligible.
pub(super) fn production_stage<'a>(
    selections: &std::collections::BTreeMap<crate::domain::id::ChannelId, StageId>,
    channel: &'a crate::app_controller::snapshot::ProductionChannelPreview,
) -> Option<&'a StageId> {
    let selected = selections.get(&channel.channel_id);
    channel
        .stages
        .iter()
        .find(|stage| Some(&stage.stage_id) == selected)
        .or_else(|| channel.stages.first())
        .map(|stage| &stage.stage_id)
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StageSelection {
    context: Option<SelectionContext>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SelectionContext {
    channel: Option<ChannelId>,
    session_id: ModeSessionId,
    available: Vec<StageId>,
    selected: Option<StageId>,
}

impl StageSelection {
    pub fn selected(&self) -> Option<&StageId> {
        self.context.as_ref()?.selected.as_ref()
    }

    pub fn select(&mut self, stage_id: StageId) {
        let Some(context) = self.context.as_mut() else {
            return;
        };
        if context.available.contains(&stage_id) {
            context.selected = Some(stage_id);
        }
    }

    pub(super) fn clear_selected(&mut self) {
        if let Some(context) = self.context.as_mut() {
            context.selected = None;
        }
    }

    pub fn clear(&mut self) {
        self.context = None;
    }

    pub fn reconcile(&mut self, screen: &Screen, channel: Option<&ChannelId>) {
        let (session_id, available) = match screen {
            Screen::Edit(screen) => (
                screen.mode_session_id,
                super::edit::stages(&screen.draft, channel)
                    .iter()
                    .map(|stage| stage.stage_id.clone())
                    .collect::<Vec<_>>(),
            ),
            Screen::Production(_) | Screen::Home | Screen::Unavailable => {
                self.clear();
                return;
            }
        };

        let same_session = self.context.as_ref().is_some_and(|context| {
            context.session_id == session_id && context.channel.as_ref() == channel
        });
        if !same_session {
            self.context = Some(SelectionContext {
                channel: channel.cloned(),
                session_id,
                selected: available.first().cloned(),
                available,
            });
            return;
        }

        let context = self
            .context
            .as_mut()
            .expect("same selection session expected");
        if let Some(selected) = context.selected.as_ref()
            && !available.contains(selected)
        {
            let old_index = context
                .available
                .iter()
                .position(|stage_id| stage_id == selected)
                .unwrap_or(0);
            context.selected = available
                .get(old_index)
                .or_else(|| available.last())
                .cloned();
        } else if context.selected.is_none() {
            context.selected = available.first().cloned();
        }
        context.available = available;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app_controller::snapshot::{
            DraftConfigSnapshot, EditScreenSnapshot, ProductionChannelPreview,
            ProductionStagePreview, ProductionStageVisualization,
        },
        domain::id::{ModeSessionIdGenerator, SchemeId},
        scheme::{DecisionRule, NormalizedRoi, StageConfig},
    };
    use std::path::PathBuf;

    fn id(value: &str) -> StageId {
        StageId::new(value).unwrap()
    }

    fn parameters() -> crate::scheme::ParameterValue {
        crate::gui::form::ColorMeanMatchForm {
            roi_x: "0".into(),
            roi_y: "0".into(),
            roi_width: "1".into(),
            roi_height: "1".into(),
            target_h_deg: "0".into(),
            target_s: "0".into(),
            target_v: "0".into(),
            tolerance_h_deg: "0".into(),
            tolerance_s: "0".into(),
            tolerance_v: "0".into(),
            tolerance_edit_mode: crate::gui::tolerance::ToleranceEditMode::Detailed,
            tolerance_percent_state: crate::gui::tolerance::TolerancePercentState::Mapped(0),
            tolerance_percent_input: crate::gui::tolerance::TolerancePercentInput::mapped(0),
        }
        .parameters()
        .unwrap()
    }

    fn edit(session_id: ModeSessionId, ids: &[&str]) -> Screen {
        Screen::Edit(EditScreenSnapshot {
            mode_session_id: session_id,
            config_path: PathBuf::new(),
            draft: DraftConfigSnapshot {
                draft_content_id: Default::default(),
                editors: Default::default(),
                draft_version: 0,
                scheme_id: SchemeId::new("scheme").unwrap(),
                revision: 0,
                name: String::new(),
                channels: crate::gui::test_channels(
                    ids.iter()
                        .map(|value| StageConfig {
                            stage_id: id(value),
                            display_name: format!("Stage {value}"),
                            operator_id: crate::domain::id::OperatorId::new("color_mean_match")
                                .unwrap(),
                            enabled: true,
                            parameters: parameters(),
                        })
                        .collect(),
                ),
                decision_rule: DecisionRule::AlwaysPass,
            },
            latest_accepted: None,
            presentation_source: None,
            presentation: None,
        })
    }

    fn production(channel: &str, ids: &[&str]) -> ProductionChannelPreview {
        ProductionChannelPreview {
            channel_id: crate::domain::id::ChannelId::new(channel).unwrap(),
            display_name: "Same".into(),
            stages: ids
                .iter()
                .map(|value| ProductionStagePreview {
                    stage_id: id(value),
                    display_name: "Duplicate name".into(),
                    enabled: true,
                    visualization: if *value == "shape" {
                        ProductionStageVisualization::ShapeSearchRoi(NormalizedRoi {
                            x: 0.0,
                            y: 0.0,
                            width: 1.0,
                            height: 1.0,
                        })
                    } else {
                        ProductionStageVisualization::ColorRoi(NormalizedRoi {
                            x: 0.0,
                            y: 0.0,
                            width: 1.0,
                            height: 1.0,
                        })
                    },
                })
                .collect(),
        }
    }

    #[test]
    fn defaults_selects_and_empty_lists_are_deterministic() {
        let sessions = ModeSessionIdGenerator::new();
        let session = sessions.next();
        let mut state = StageSelection::default();
        state.reconcile(
            &edit(session, &["a", "b"]),
            Some(&crate::gui::main_channel()),
        );
        assert_eq!(state.selected(), Some(&id("a")));

        state.reconcile(&edit(session, &[]), Some(&crate::gui::main_channel()));
        assert_eq!(state.selected(), None);
        assert_eq!(
            production_stage(&Default::default(), &production("left", &["p"])),
            Some(&id("p"))
        );
    }

    #[test]
    fn user_selection_move_and_skipped_snapshot_keep_identity() {
        let session = ModeSessionIdGenerator::new().next();
        let mut state = StageSelection::default();
        state.reconcile(
            &edit(session, &["a", "b", "c"]),
            Some(&crate::gui::main_channel()),
        );
        state.select(id("b"));
        state.reconcile(
            &edit(session, &["c", "b", "a"]),
            Some(&crate::gui::main_channel()),
        );
        assert_eq!(state.selected(), Some(&id("b")));
        state.reconcile(
            &edit(session, &["x", "b"]),
            Some(&crate::gui::main_channel()),
        );
        assert_eq!(state.selected(), Some(&id("b")));
    }

    #[test]
    fn duplicate_display_names_still_select_by_stage_id() {
        let left = production("left", &["first", "second"]);
        let right = production("right", &["third", "fourth"]);
        let selections = [
            (left.channel_id.clone(), id("second")),
            (right.channel_id.clone(), id("fourth")),
        ]
        .into();
        assert_eq!(production_stage(&selections, &left), Some(&id("second")));
        assert_eq!(production_stage(&selections, &right), Some(&id("fourth")));
        assert_eq!(
            production_stage(&selections, &production("left", &["second", "first"])),
            Some(&id("second"))
        );
    }

    #[test]
    fn shape_preview_is_selected_by_its_stage_id() {
        let channel = production("right", &["color", "shape"]);
        let selections = [(channel.channel_id.clone(), id("shape"))].into();
        assert_eq!(production_stage(&selections, &channel), Some(&id("shape")));
    }

    #[test]
    fn deletion_prefers_successor_then_predecessor_and_other_deletion_is_stable() {
        let session = ModeSessionIdGenerator::new().next();
        let mut state = StageSelection::default();
        state.reconcile(
            &edit(session, &["a", "b", "c"]),
            Some(&crate::gui::main_channel()),
        );
        state.select(id("b"));
        state.reconcile(
            &edit(session, &["a", "c"]),
            Some(&crate::gui::main_channel()),
        );
        assert_eq!(state.selected(), Some(&id("c")));
        state.reconcile(&edit(session, &["a"]), Some(&crate::gui::main_channel()));
        assert_eq!(state.selected(), Some(&id("a")));
        state.reconcile(
            &edit(session, &["a", "d"]),
            Some(&crate::gui::main_channel()),
        );
        assert_eq!(state.selected(), Some(&id("a")));
    }

    #[test]
    fn new_session_home_and_unavailable_reset_selection() {
        let sessions = ModeSessionIdGenerator::new();
        let mut state = StageSelection::default();
        state.reconcile(
            &edit(sessions.next(), &["a", "b"]),
            Some(&crate::gui::main_channel()),
        );
        state.select(id("b"));
        state.reconcile(
            &edit(sessions.next(), &["a", "b"]),
            Some(&crate::gui::main_channel()),
        );
        assert_eq!(state.selected(), Some(&id("a")));
        state.reconcile(&Screen::Home, None);
        assert_eq!(state.selected(), None);
        state.reconcile(
            &edit(sessions.next(), &["p"]),
            Some(&crate::gui::main_channel()),
        );
        state.reconcile(&Screen::Unavailable, None);
        assert_eq!(state.selected(), None);
    }
}
