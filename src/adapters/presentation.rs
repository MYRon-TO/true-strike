//! Built-in operator presentation projectors.

use std::sync::Arc;

use crate::{
    application::presentation::{
        OperatorPresentationProjector, OperatorPresentationRegistry, ProductionStageVisualization,
    },
    builtin_operators::{color_mean_match, shape_template_match},
    scheme::StageConfig,
};

struct ColorProjector;
impl OperatorPresentationProjector for ColorProjector {
    fn project(&self, stage: &StageConfig) -> ProductionStageVisualization {
        ProductionStageVisualization::ColorRoi(
            color_mean_match::parse_validated(&stage.parameters).roi,
        )
    }
}

struct ShapeProjector;
impl OperatorPresentationProjector for ShapeProjector {
    fn project(&self, stage: &StageConfig) -> ProductionStageVisualization {
        ProductionStageVisualization::ShapeSearchRoi(
            shape_template_match::parse_validated_search_roi(&stage.parameters),
        )
    }
}

#[must_use]
pub fn builtin_registry() -> OperatorPresentationRegistry {
    OperatorPresentationRegistry::new([
        (
            color_mean_match::descriptor().config.operator_id,
            Arc::new(ColorProjector) as Arc<dyn OperatorPresentationProjector>,
        ),
        (
            shape_template_match::descriptor().config.operator_id,
            Arc::new(ShapeProjector) as Arc<dyn OperatorPresentationProjector>,
        ),
    ])
}
