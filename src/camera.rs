//! Camera protocol and concrete adapter compatibility boundary.

pub use true_strike_application::camera::{
    CameraActorProjection, CameraDeviceSummary, CameraEnumerationError, CameraOpenError,
    OpenCameraResponse, StopCameraResponse,
};

pub mod actor {
    pub use true_strike_application::camera::actor::*;
}
pub mod adapter {
    pub use true_strike_application::camera::adapter::*;
}
pub mod message {
    pub use true_strike_application::camera::message::*;
}
pub mod nokhwa_adapter;
pub use nokhwa_adapter::NokhwaCameraFactory;

#[cfg(test)]
pub(crate) mod fake {
    pub use true_strike_application::test_support::*;
}
