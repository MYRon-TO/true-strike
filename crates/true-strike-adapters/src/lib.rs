//! Concrete production adapters.

mod v4l_camera;

#[allow(deprecated)]
pub use v4l_camera::{NokhwaCameraFactory, V4lCameraFactory};
