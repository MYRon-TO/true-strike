//! GUI-local current-stage selection and snapshot reconciliation.

use crate::{
    app_controller::snapshot::Screen,
    domain::id::{ModeSessionId, StageId},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ModeKind {
    Edit,
    Production,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StageSelection {
    context: Option<SelectionContext>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SelectionContext {
    mode: ModeKind,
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

    pub fn reconcile(&mut self, screen: &Screen) {
        let (mode, session_id, available) = match screen {
            Screen::Edit(screen) => (
                ModeKind::Edit,
                screen.mode_session_id,
                screen
                    .draft
                    .stages
                    .iter()
                    .map(|stage| stage.stage_id.clone())
                    .collect::<Vec<_>>(),
            ),
            Screen::Production(screen) => (
                ModeKind::Production,
                screen.mode_session_id,
                screen
                    .stages
                    .iter()
                    .map(|stage| stage.stage_id.clone())
                    .collect::<Vec<_>>(),
            ),
            Screen::Home | Screen::Unavailable => {
                self.clear();
                return;
            }
        };

        let same_session = self
            .context
            .as_ref()
            .is_some_and(|context| context.mode == mode && context.session_id == session_id);
        if !same_session {
            self.context = Some(SelectionContext {
                mode,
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
            DraftConfigSnapshot, EditScreenSnapshot, ProductionScreenSnapshot,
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
                editors: Default::default(),
                draft_version: 0,
                scheme_id: SchemeId::new("scheme").unwrap(),
                revision: 0,
                name: String::new(),
                stages: ids
                    .iter()
                    .map(|value| StageConfig {
                        stage_id: id(value),
                        display_name: format!("Stage {value}"),
                        operator_id: crate::domain::id::OperatorId::new("color_mean_match")
                            .unwrap(),
                        enabled: true,
                        parameters: parameters(),
                    })
                    .collect(),
                decision_rule: DecisionRule::AlwaysPass,
            },
            presentation: None,
        })
    }

    fn production(session_id: ModeSessionId, ids: &[&str]) -> Screen {
        Screen::Production(ProductionScreenSnapshot {
            mode_session_id: session_id,
            config_path: PathBuf::new(),
            scheme_id: SchemeId::new("scheme").unwrap(),
            scheme_revision: 0,
            scheme_name: String::new(),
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
            presentation: None,
        })
    }

    #[test]
    fn defaults_selects_and_empty_lists_are_deterministic() {
        let sessions = ModeSessionIdGenerator::new();
        let session = sessions.next();
        let mut state = StageSelection::default();
        state.reconcile(&edit(session, &["a", "b"]));
        assert_eq!(state.selected(), Some(&id("a")));

        state.reconcile(&edit(session, &[]));
        assert_eq!(state.selected(), None);
        state.reconcile(&production(sessions.next(), &["p"]));
        assert_eq!(state.selected(), Some(&id("p")));
    }

    #[test]
    fn user_selection_move_and_skipped_snapshot_keep_identity() {
        let session = ModeSessionIdGenerator::new().next();
        let mut state = StageSelection::default();
        state.reconcile(&edit(session, &["a", "b", "c"]));
        state.select(id("b"));
        state.reconcile(&edit(session, &["c", "b", "a"]));
        assert_eq!(state.selected(), Some(&id("b")));
        state.reconcile(&edit(session, &["x", "b"]));
        assert_eq!(state.selected(), Some(&id("b")));
    }

    #[test]
    fn duplicate_display_names_still_select_by_stage_id() {
        let session = ModeSessionIdGenerator::new().next();
        let mut state = StageSelection::default();
        state.reconcile(&production(session, &["first", "second"]));
        state.select(id("second"));
        assert_eq!(state.selected(), Some(&id("second")));
        state.reconcile(&production(session, &["second", "first"]));
        assert_eq!(state.selected(), Some(&id("second")));
    }

    #[test]
    fn shape_preview_is_selected_by_its_stage_id() {
        let session = ModeSessionIdGenerator::new().next();
        let mut state = StageSelection::default();
        state.reconcile(&production(session, &["color", "shape"]));
        state.select(id("shape"));
        assert_eq!(state.selected(), Some(&id("shape")));
    }

    #[test]
    fn deletion_prefers_successor_then_predecessor_and_other_deletion_is_stable() {
        let session = ModeSessionIdGenerator::new().next();
        let mut state = StageSelection::default();
        state.reconcile(&edit(session, &["a", "b", "c"]));
        state.select(id("b"));
        state.reconcile(&edit(session, &["a", "c"]));
        assert_eq!(state.selected(), Some(&id("c")));
        state.reconcile(&edit(session, &["a"]));
        assert_eq!(state.selected(), Some(&id("a")));
        state.reconcile(&edit(session, &["a", "d"]));
        assert_eq!(state.selected(), Some(&id("a")));
    }

    #[test]
    fn new_session_home_and_unavailable_reset_selection() {
        let sessions = ModeSessionIdGenerator::new();
        let mut state = StageSelection::default();
        state.reconcile(&edit(sessions.next(), &["a", "b"]));
        state.select(id("b"));
        state.reconcile(&edit(sessions.next(), &["a", "b"]));
        assert_eq!(state.selected(), Some(&id("a")));
        state.reconcile(&Screen::Home);
        assert_eq!(state.selected(), None);
        state.reconcile(&production(sessions.next(), &["p"]));
        state.reconcile(&Screen::Unavailable);
        assert_eq!(state.selected(), None);
    }
}
