//! Camera protocol and SDK-independent capture boundary.

pub mod actor;
pub mod adapter;
pub mod message;
pub mod nokhwa_adapter;

#[cfg(test)]
pub(crate) mod fake;

pub use message::{
    CameraActorProjection, CameraStartRejectReason, StartCameraResponse, StopCameraResponse,
};
pub use nokhwa_adapter::NokhwaCameraFactory;
