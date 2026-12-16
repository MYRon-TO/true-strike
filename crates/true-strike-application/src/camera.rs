//! Camera protocol and SDK-independent capture boundary.

pub mod actor;
pub mod adapter;
pub mod message;

#[cfg(any(test, feature = "test-support"))]
pub mod fake;

pub use adapter::{CameraDeviceSummary, CameraEnumerationError, CameraOpenError};
pub use message::{
    CameraActorProjection, CameraStopReason, OpenCameraResponse, StopCameraResponse,
};
