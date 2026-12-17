//! Read-only operator presentation projection boundary.

use std::{collections::HashMap, sync::Arc};

use crate::{
    domain::id::OperatorId,
    scheme::{NormalizedRoi, StageConfig},
};

#[derive(Clone, Debug, PartialEq)]
pub enum ProductionStageVisualization {
    ColorRoi(NormalizedRoi),
    ShapeSearchRoi(NormalizedRoi),
    None,
}

pub trait OperatorPresentationProjector: Send + Sync {
    fn project(&self, stage: &StageConfig) -> ProductionStageVisualization;
}

#[derive(Clone, Default)]
pub struct OperatorPresentationRegistry {
    projectors: HashMap<OperatorId, Arc<dyn OperatorPresentationProjector>>,
    editors: HashMap<OperatorId, Arc<dyn super::editing::OperatorEditingAdapter>>,
}

impl OperatorPresentationRegistry {
    #[must_use]
    pub fn new(
        projectors: impl IntoIterator<Item = (OperatorId, Arc<dyn OperatorPresentationProjector>)>,
    ) -> Self {
        Self {
            projectors: projectors.into_iter().collect(),
            editors: HashMap::new(),
        }
    }

    #[must_use]
    pub fn project(&self, stage: &StageConfig) -> ProductionStageVisualization {
        self.projectors
            .get(&stage.operator_id)
            .map_or(ProductionStageVisualization::None, |projector| {
                projector.project(stage)
            })
    }

    #[must_use]
    pub fn with_editors(
        mut self,
        editors: impl IntoIterator<Item = (OperatorId, Arc<dyn super::editing::OperatorEditingAdapter>)>,
    ) -> Self {
        self.editors = editors.into_iter().collect();
        self
    }

    pub fn editor_values(&self, stage: &StageConfig) -> super::editing::EditorValues {
        self.editors
            .get(&stage.operator_id)
            .map_or(super::editing::EditorValues::Unsupported, |adapter| {
                adapter.project(stage)
            })
    }

    #[doc(hidden)]
    pub fn edit(
        &self,
        config: &crate::scheme::InspectionSchemeConfig,
        request: &super::editing::EditRequest,
        candidate: Option<&super::editing::StoredCandidate>,
    ) -> Result<crate::scheme::DraftMutation, &'static str> {
        use super::editing::EditRequest as R;
        use crate::scheme::DraftMutation as M;
        let stage_id = match request {
            R::SetName(name) => return Ok(M::SetName(name.clone())),
            R::InsertChannel {
                channel_id,
                display_name,
                before_channel_id,
            } => {
                return Ok(M::InsertChannel {
                    channel_id: channel_id.clone(),
                    display_name: display_name.clone(),
                    before_channel_id: before_channel_id.clone(),
                });
            }
            R::RemoveChannel(id) => return Ok(M::RemoveChannel(id.clone())),
            R::MoveChannel {
                channel_id,
                before_channel_id,
            } => {
                return Ok(M::MoveChannel {
                    channel_id: channel_id.clone(),
                    before_channel_id: before_channel_id.clone(),
                });
            }
            R::SetChannelDisplayName {
                channel_id,
                display_name,
            } => {
                return Ok(M::SetChannelDisplayName {
                    channel_id: channel_id.clone(),
                    display_name: display_name.clone(),
                });
            }
            R::SetStageDisplayName {
                stage_id,
                display_name,
            } => {
                return Ok(M::SetStageDisplayName {
                    stage_id: stage_id.clone(),
                    display_name: display_name.clone(),
                });
            }
            R::RemoveStage(id) => return Ok(M::RemoveStage(id.clone())),
            R::SetStageEnabled { stage_id, enabled } => {
                return Ok(M::SetStageEnabled {
                    stage_id: stage_id.clone(),
                    enabled: *enabled,
                });
            }
            R::MoveStage {
                stage_id,
                before_stage_id,
            } => {
                return Ok(M::MoveStage {
                    stage_id: stage_id.clone(),
                    before_stage_id: before_stage_id.clone(),
                });
            }
            R::SetDecisionRule(rule) => return Ok(M::SetDecisionRule(rule.clone())),
            R::UpdateColor { stage_id, .. } | R::UpdateShape { stage_id, .. } => Some(stage_id),
            _ => None,
        };
        let operator_id = if let Some(stage_id) = stage_id {
            &config
                .channels
                .iter()
                .flat_map(|channel| &channel.stages)
                .find(|stage| &stage.stage_id == stage_id)
                .ok_or("stage not found")?
                .operator_id
        } else {
            match request {
                R::InsertColor { operator_id, .. } => operator_id,
                R::ConfirmColor { token, .. } | R::ConfirmShape { token, .. } => {
                    token.operator_id()
                }
                _ => unreachable!(),
            }
        };
        let candidate = candidate.map(super::editing::AuthoringCandidate::from);
        self.editors
            .get(operator_id)
            .ok_or("unsupported editor")?
            .mutation(config, request, candidate.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{domain::id::StageId, scheme::ParameterValue};

    #[test]
    fn unknown_operator_projects_to_none_without_parsing_parameters() {
        let stage = StageConfig {
            stage_id: StageId::new("stage").unwrap(),
            display_name: "Unknown".into(),
            operator_id: OperatorId::new("unknown").unwrap(),
            enabled: true,
            parameters: ParameterValue::Bool(true),
        };
        assert_eq!(
            OperatorPresentationRegistry::default().project(&stage),
            ProductionStageVisualization::None
        );
    }
}
