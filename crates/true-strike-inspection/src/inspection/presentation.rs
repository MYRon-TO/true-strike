//! Immutable values retained for inspection result presentation.

use crate::domain::{
    frame::FrameSet,
    id::{ChannelId, StageId},
};
use crate::inspection::{
    message::InspectionMetadata,
    result::{InspectionCoreOutput, InspectionError},
};

/// The completed business result; it does not duplicate inspection metadata.
pub type InspectionResult = InspectionCoreOutput;

/// Immutable identity of one executable stage in its pinned plan order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresentationStageIdentity {
    channel_id: ChannelId,
    stage_id: StageId,
    display_name: String,
}

impl PresentationStageIdentity {
    pub fn new(channel_id: ChannelId, stage_id: StageId, display_name: String) -> Self {
        Self {
            channel_id,
            stage_id,
            display_name,
        }
    }

    pub fn channel_id(&self) -> &ChannelId {
        &self.channel_id
    }

    pub fn stage_id(&self) -> &StageId {
        &self.stage_id
    }

    pub fn display_name(&self) -> &str {
        &self.display_name
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum InspectionPresentationOutcome {
    Completed(InspectionResult),
    Failed(InspectionError),
}

/// A self-contained completed or failed presentation value.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectionPresentation {
    metadata: InspectionMetadata,
    frame_set: FrameSet,
    stage_identities: Vec<PresentationStageIdentity>,
    outcome: InspectionPresentationOutcome,
}

impl InspectionPresentation {
    pub fn new(
        metadata: InspectionMetadata,
        frame_set: FrameSet,
        stage_identities: Vec<PresentationStageIdentity>,
        outcome: InspectionPresentationOutcome,
    ) -> Self {
        Self {
            metadata,
            frame_set,
            stage_identities,
            outcome,
        }
    }

    pub fn metadata(&self) -> &InspectionMetadata {
        &self.metadata
    }
    pub fn frame_set(&self) -> &FrameSet {
        &self.frame_set
    }
    pub fn stage_identities(&self) -> &[PresentationStageIdentity] {
        &self.stage_identities
    }
    pub fn outcome(&self) -> &InspectionPresentationOutcome {
        &self.outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId},
        time::UtcTimestamp,
    };
    use crate::inspection::{
        message::{InspectionKind, InspectionScope},
        result::{
            ChannelOutput, InspectionCoreOutput, InspectionDecision, ScopeResult, Visualization,
        },
    };
    use std::sync::Arc;

    #[test]
    fn presentation_owns_one_metadata_frame_and_outcome() {
        let frame = Arc::new(Frame::new(
            FrameIdGenerator::new().next(),
            UtcTimestamp::new(1, 0).unwrap(),
            Rgb8Image::try_from_packed_bytes(1, 1, vec![1, 2, 3]).unwrap(),
        ));
        let channel = ChannelId::new("left").unwrap();
        let frames = FrameSet::new([(channel.clone(), frame.clone())]).unwrap();
        let metadata = InspectionMetadata::new(
            InspectionIdGenerator::new().next(),
            ModeSessionIdGenerator::new().next(),
            InspectionKind::Production,
            InspectionScope::Workpiece,
            frames.frame_ids(),
            SchemeId::new("scheme").unwrap(),
            2,
            UtcTimestamp::new(2, 0).unwrap(),
        );
        let presentation = InspectionPresentation::new(
            metadata.clone(),
            frames,
            vec![
                PresentationStageIdentity::new(
                    channel.clone(),
                    StageId::new("first").unwrap(),
                    "Shared name".into(),
                ),
                PresentationStageIdentity::new(
                    channel.clone(),
                    StageId::new("second").unwrap(),
                    "Shared name".into(),
                ),
            ],
            InspectionPresentationOutcome::Completed(InspectionCoreOutput {
                scope_result: ScopeResult::Workpiece(InspectionDecision::Pass),
                channels: vec![ChannelOutput {
                    channel_id: ChannelId::new("left").unwrap(),
                    stage_outputs: vec![],
                    measurements: vec![],
                    defects: vec![],
                    visualization: Visualization::None,
                }],
            }),
        );

        drop(frame);
        assert_eq!(presentation.metadata(), &metadata);
        assert_eq!(&presentation.frame_set().frame_ids(), metadata.frame_ids());
        assert_eq!(presentation.stage_identities().len(), 2);
        assert_eq!(
            presentation.stage_identities()[0].stage_id().as_str(),
            "first"
        );
        assert_eq!(
            presentation.stage_identities()[0].display_name(),
            "Shared name"
        );
        assert_eq!(
            presentation.stage_identities()[1].stage_id().as_str(),
            "second"
        );
        assert_eq!(
            presentation.stage_identities()[1].display_name(),
            "Shared name"
        );
        assert!(matches!(
            presentation.outcome(),
            InspectionPresentationOutcome::Completed(_)
        ));
    }
}
