use super::*;

fn metadata(kind: InspectionKind) -> crate::inspection::message::InspectionMetadata {
    use crate::domain::{
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId},
        time::UtcTimestamp,
    };
    crate::inspection::message::InspectionMetadata::new(
        InspectionIdGenerator::new().next(),
        ModeSessionIdGenerator::new().next(),
        kind,
        InspectionScope::Workpiece,
        [(
            ChannelId::new("main").unwrap(),
            FrameIdGenerator::new().next(),
        )]
        .into(),
        SchemeId::new("scheme").unwrap(),
        1,
        UtcTimestamp::new(1, 0).unwrap(),
    )
}

mod exit;
mod messages;
mod previews;
mod results;
mod startup;
