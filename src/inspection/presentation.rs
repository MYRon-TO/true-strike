//! Immutable values retained for inspection result presentation.

use std::sync::Arc;

use crate::domain::frame::Frame;
use crate::inspection::{
    message::InspectionMetadata,
    result::{InspectionCoreOutput, InspectionError},
};

/// The completed business result; it does not duplicate inspection metadata.
pub type InspectionResult = InspectionCoreOutput;

#[derive(Clone, Debug, PartialEq)]
pub enum InspectionPresentationOutcome {
    Completed(InspectionResult),
    Failed(InspectionError),
}

/// A self-contained completed or failed presentation value.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectionPresentation {
    metadata: InspectionMetadata,
    frame: Arc<Frame>,
    outcome: InspectionPresentationOutcome,
}

impl InspectionPresentation {
    pub fn new(
        metadata: InspectionMetadata,
        frame: Arc<Frame>,
        outcome: InspectionPresentationOutcome,
    ) -> Self {
        Self {
            metadata,
            frame,
            outcome,
        }
    }

    pub fn metadata(&self) -> &InspectionMetadata {
        &self.metadata
    }
    pub fn frame(&self) -> &Arc<Frame> {
        &self.frame
    }
    pub fn outcome(&self) -> &InspectionPresentationOutcome {
        &self.outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        frame::Rgb8Image,
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId},
        time::UtcTimestamp,
    };
    use crate::inspection::{
        message::InspectionKind,
        result::{InspectionCoreOutput, InspectionDecision, Visualization},
    };

    #[test]
    fn presentation_owns_one_metadata_frame_and_outcome() {
        let frame = Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
        ));
        let metadata = InspectionMetadata::new(
            InspectionIdGenerator::new().next(),
            ModeSessionIdGenerator::new().next(),
            InspectionKind::Production,
            frame.frame_id(),
            SchemeId::new("scheme").unwrap(),
            2,
            UtcTimestamp::new(2, 0).unwrap(),
        );
        let presentation = InspectionPresentation::new(
            metadata.clone(),
            Arc::clone(&frame),
            InspectionPresentationOutcome::Completed(InspectionCoreOutput {
                decision: InspectionDecision::Pass,
                stage_outputs: vec![],
                measurements: vec![],
                defects: vec![],
                visualization: Visualization::None,
            }),
        );

        drop(frame);
        assert_eq!(presentation.metadata(), &metadata);
        assert_eq!(presentation.frame().frame_id(), metadata.frame_id());
        assert!(matches!(
            presentation.outcome(),
            InspectionPresentationOutcome::Completed(_)
        ));
    }
}
