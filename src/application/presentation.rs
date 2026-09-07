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
}

impl OperatorPresentationRegistry {
    #[must_use]
    pub fn new(
        projectors: impl IntoIterator<Item = (OperatorId, Arc<dyn OperatorPresentationProjector>)>,
    ) -> Self {
        Self {
            projectors: projectors.into_iter().collect(),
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
