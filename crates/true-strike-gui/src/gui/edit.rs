//! Pure edit-screen synchronization, mutation helpers, and error targeting.

use crate::{
    app_controller::{message::ModifyDraftResponse, snapshot::DraftConfigSnapshot},
    application::editing::{EditRequest, EditorValues},
    domain::id::{ChannelId, StageId},
    scheme::{ConfigLocation, DecisionRuleLocation, StageLocation},
};

use super::{expression::DecisionRuleForm, form::ColorMeanMatchForm};

#[derive(Clone, Debug, PartialEq)]
pub struct EditFormState {
    pub source_version: u64,
    pub name: String,
    pub stages: Vec<StageFormState>,
    pub decision_rule: DecisionRuleForm,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StageFormState {
    pub stage_id: StageId,
    pub display_name: String,
    pub enabled: bool,
    pub parameters: Option<ColorMeanMatchForm>,
}

pub(super) fn stages<'a>(
    snapshot: &'a DraftConfigSnapshot,
    channel: Option<&ChannelId>,
) -> &'a [crate::scheme::StageConfig] {
    snapshot
        .channels
        .iter()
        .find(|c| Some(&c.channel_id) == channel)
        .map_or(&[], |c| &c.stages)
}

impl EditFormState {
    pub fn from_snapshot(snapshot: &DraftConfigSnapshot, channel: Option<&ChannelId>) -> Self {
        Self {
            source_version: snapshot.draft_version,
            name: snapshot.name.clone(),
            stages: stages(snapshot, channel)
                .iter()
                .map(|stage| StageFormState {
                    stage_id: stage.stage_id.clone(),
                    display_name: stage.display_name.clone(),
                    enabled: stage.enabled,
                    parameters: match snapshot.editors.get(&stage.stage_id) {
                        Some(EditorValues::Color(values)) => {
                            Some(ColorMeanMatchForm::from_values(values))
                        }
                        _ => None,
                    },
                })
                .collect(),
            decision_rule: DecisionRuleForm::from_rule(&snapshot.decision_rule),
        }
    }

    pub fn set_name_mutation(&self) -> EditRequest {
        EditRequest::SetName(self.name.clone())
    }

    pub fn stage_display_name_mutation(&self, stage_id: StageId) -> Option<EditRequest> {
        self.stages
            .iter()
            .find(|stage| stage.stage_id == stage_id)
            .map(|stage| EditRequest::SetStageDisplayName {
                stage_id,
                display_name: stage.display_name.clone(),
            })
    }
    pub fn remove_stage(stage_id: StageId) -> EditRequest {
        EditRequest::RemoveStage(stage_id)
    }
    pub fn set_enabled(stage_id: StageId, enabled: bool) -> EditRequest {
        EditRequest::SetStageEnabled { stage_id, enabled }
    }
    pub fn move_stage(stage_id: StageId, before_stage_id: Option<StageId>) -> EditRequest {
        EditRequest::MoveStage {
            stage_id,
            before_stage_id,
        }
    }
    pub fn decision_rule_mutation(&self) -> Result<EditRequest, &'static str> {
        self.decision_rule
            .build()
            .map(EditRequest::SetDecisionRule)
            .map_err(|error| error.0)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ModifyObservation {
    response_version: Option<u64>,
    observed_version: Option<u64>,
}

impl ModifyObservation {
    pub fn start() -> Self {
        Self::default()
    }
    pub fn observe_snapshot(&mut self, version: u64) {
        self.observed_version = Some(version);
    }
    pub fn observe_response(&mut self, response: &ModifyDraftResponse) -> ModifyOutcome {
        match response {
            ModifyDraftResponse::DraftModified(version) => {
                self.response_version = Some(*version);
                ModifyOutcome::PendingOrComplete(self.is_complete())
            }
            ModifyDraftResponse::ShuttingDown
            | ModifyDraftResponse::DraftVersionConflict { .. }
            | ModifyDraftResponse::ConfigInvalid { .. }
            | ModifyDraftResponse::InvalidMode(_) => {
                ModifyOutcome::Failed(super::texts::modify_error_text(response))
            }
        }
    }
    pub fn is_complete(&self) -> bool {
        matches!((self.response_version, self.observed_version), (Some(target), Some(observed)) if observed >= target)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ModifyOutcome {
    PendingOrComplete(bool),
    Failed(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ErrorTarget {
    Root,
    SchemeId,
    Revision,
    Name,
    Channels,
    Channel {
        index: u64,
        field: crate::scheme::ChannelLocation,
    },
    Stage {
        channel_index: u64,
        index: u64,
        area: StageErrorArea,
    },
    DecisionRule(DecisionErrorArea),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EditError {
    pub target: ErrorTarget,
    pub message: String,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageErrorArea {
    Whole,
    DisplayName,
    StageId,
    OperatorId,
    Enabled,
    Parameters,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecisionErrorArea {
    Whole,
    Kind,
    Expression,
}

pub fn error_target(location: &ConfigLocation) -> ErrorTarget {
    match location {
        ConfigLocation::Root => ErrorTarget::Root,
        ConfigLocation::SchemeId => ErrorTarget::SchemeId,
        ConfigLocation::Revision => ErrorTarget::Revision,
        ConfigLocation::Name => ErrorTarget::Name,
        ConfigLocation::Channels => ErrorTarget::Channels,
        ConfigLocation::Channel { index, field } => ErrorTarget::Channel {
            index: *index,
            field: field.clone(),
        },
        ConfigLocation::Stage {
            channel_index,
            index,
            location,
        } => ErrorTarget::Stage {
            channel_index: *channel_index,
            index: *index,
            area: match location {
                StageLocation::Self_ => StageErrorArea::Whole,
                StageLocation::StageId => StageErrorArea::StageId,
                StageLocation::DisplayName => StageErrorArea::DisplayName,
                StageLocation::OperatorId => StageErrorArea::OperatorId,
                StageLocation::Enabled => StageErrorArea::Enabled,
                StageLocation::Parameters(_) => StageErrorArea::Parameters,
            },
        },
        ConfigLocation::DecisionRule(location) => ErrorTarget::DecisionRule(match location {
            DecisionRuleLocation::Self_ => DecisionErrorArea::Whole,
            DecisionRuleLocation::Kind => DecisionErrorArea::Kind,
            DecisionRuleLocation::Expression(_) => DecisionErrorArea::Expression,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheme::{ExpressionPath, ParameterPath};

    #[test]
    fn response_first_snapshot_first_and_skipped_version_all_complete() {
        let response = ModifyDraftResponse::DraftModified(4);
        let mut response_first = ModifyObservation::start();
        assert_eq!(
            response_first.observe_response(&response),
            ModifyOutcome::PendingOrComplete(false)
        );
        response_first.observe_snapshot(4);
        assert!(response_first.is_complete());

        let mut snapshot_first = ModifyObservation::start();
        snapshot_first.observe_snapshot(4);
        assert_eq!(
            snapshot_first.observe_response(&response),
            ModifyOutcome::PendingOrComplete(true)
        );

        let mut skipped = ModifyObservation::start();
        skipped.observe_snapshot(7);
        skipped.observe_response(&response);
        assert!(skipped.is_complete());
    }

    #[test]
    fn failure_does_not_claim_success() {
        let mut state = ModifyObservation::start();
        assert!(matches!(
            state.observe_response(&ModifyDraftResponse::DraftVersionConflict {
                expected: 1,
                actual: 2
            }),
            ModifyOutcome::Failed(_)
        ));
        assert!(!state.is_complete());
    }

    #[test]
    fn stage_display_name_mutation_is_single_and_stage_scoped() {
        let stage_id = StageId::new("stage_a").unwrap();
        let form = EditFormState {
            source_version: 3,
            name: "scheme".into(),
            stages: vec![StageFormState {
                stage_id: stage_id.clone(),
                display_name: "Renamed".into(),
                enabled: true,
                parameters: None,
            }],
            decision_rule: DecisionRuleForm::AlwaysPass,
        };

        assert_eq!(
            form.stage_display_name_mutation(stage_id.clone()),
            Some(EditRequest::SetStageDisplayName {
                stage_id: stage_id.clone(),
                display_name: "Renamed".into(),
            })
        );
        assert_eq!(form.stages[0].stage_id, stage_id);
        assert_eq!(
            form.stage_display_name_mutation(StageId::new("missing").unwrap()),
            None
        );
    }

    #[test]
    fn config_location_is_mapped_structurally() {
        assert_eq!(
            error_target(&ConfigLocation::Stage {
                channel_index: 1,
                index: 2,
                location: StageLocation::Parameters(ParameterPath::root())
            }),
            ErrorTarget::Stage {
                channel_index: 1,
                index: 2,
                area: StageErrorArea::Parameters
            }
        );
        assert_eq!(
            error_target(&ConfigLocation::Stage {
                channel_index: 1,
                index: 1,
                location: StageLocation::DisplayName,
            }),
            ErrorTarget::Stage {
                channel_index: 1,
                index: 1,
                area: StageErrorArea::DisplayName,
            }
        );
        assert_eq!(
            error_target(&ConfigLocation::DecisionRule(
                DecisionRuleLocation::Expression(ExpressionPath::root())
            )),
            ErrorTarget::DecisionRule(DecisionErrorArea::Expression)
        );
    }
}
