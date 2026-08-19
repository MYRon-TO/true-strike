//! Stage-four public protocol resource-boundary integration checks.

use std::sync::Arc;

use true_strike::{
    domain::{
        frame::{Frame, Rgb8Image},
        id::{FrameIdGenerator, InspectionIdGenerator, ModeSessionIdGenerator, SchemeId},
        time::UtcTimestamp,
    },
    inspection::message::{
        CancellationReason, InspectionActorProjection, InspectionEvent, InspectionKind,
        InspectionMetadata,
    },
};

fn metadata(frame: &Frame) -> InspectionMetadata {
    InspectionMetadata::new(
        InspectionIdGenerator::new().next(),
        ModeSessionIdGenerator::new().next(),
        InspectionKind::Test,
        frame.frame_id(),
        SchemeId::new("actor_integration_test").unwrap(),
        1,
        UtcTimestamp::new(2, 0).unwrap(),
    )
}

#[test]
fn projections_and_timeout_events_do_not_extend_frame_lifetime() {
    let frame = Arc::new(Frame::new(
        FrameIdGenerator::new().next(),
        UtcTimestamp::new(1, 0).unwrap(),
        Rgb8Image::try_from_packed_bytes(1, 1, vec![0, 0, 0]).unwrap(),
    ));
    let weak_frame = Arc::downgrade(&frame);
    let metadata = metadata(&frame);
    let projection =
        InspectionActorProjection::Cancelling(metadata.clone(), CancellationReason::Timeout);
    let timeout = InspectionEvent::InspectionTimedOut { metadata };

    drop(frame);
    assert!(weak_frame.upgrade().is_none());
    assert!(matches!(
        projection,
        InspectionActorProjection::Cancelling(_, CancellationReason::Timeout)
    ));
    assert!(matches!(
        timeout,
        InspectionEvent::InspectionTimedOut { .. }
    ));
}
