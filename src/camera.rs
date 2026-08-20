//! Camera protocol and SDK-independent capture boundary.

pub mod actor;
pub mod adapter;
pub mod message;

#[cfg(test)]
pub(crate) mod fake;

pub use message::{
    CameraActorProjection, CameraStartRejectReason, StartCameraResponse, StopCameraResponse,
};
