//! Reusable application boundaries for True Strike.

pub(crate) mod adapters;
pub mod app_controller;
pub mod application;
pub mod bootstrap;
#[doc(hidden)]
pub mod builtin_operators {
    pub use true_strike_inspection::operators::*;

    pub mod registry {
        pub use true_strike_inspection::descriptor::*;
    }
}
pub mod camera;
pub mod config;
pub mod domain;
pub use true_strike_domain::execution_contracts;
pub mod frame_store;
pub mod gui;
#[doc(hidden)]
pub mod inspection {
    pub use true_strike_inspection::runtime::*;
}
#[doc(hidden)]
pub mod inspection_plan {
    pub use true_strike_inspection::plan::*;
}
pub mod logging;
pub mod runtime;
pub mod scheme;
#[doc(hidden)]
pub mod scheme_config {
    pub use true_strike_inspection::config::*;
}
pub mod shape;

pub use inspection as inspection_runtime;
