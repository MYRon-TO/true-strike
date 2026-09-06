//! Built-in operator implementations and their runtime registry.

pub mod color_mean_match;
pub mod color_measurement;
pub mod registry;
pub mod shape_template_match;

pub use registry::{OperatorDescriptor, OperatorRegistry};
