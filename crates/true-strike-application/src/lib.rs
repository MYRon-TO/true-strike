//! Application use cases, runtime components, and stable ports.

pub use true_strike_domain as domain;
pub use true_strike_domain::execution_contracts;

#[doc(hidden)]
pub mod builtin_operators {
    pub use true_strike_inspection::operators::*;

    pub mod registry {
        pub use true_strike_inspection::descriptor::*;
    }
}

#[doc(hidden)]
pub mod inspection {
    pub use true_strike_inspection::runtime::*;
}

#[doc(hidden)]
pub mod inspection_plan {
    pub use true_strike_inspection::plan::*;
}

#[doc(hidden)]
pub mod scheme_config {
    pub use true_strike_inspection::config::*;
}

#[doc(hidden)]
pub mod shape {
    pub use true_strike_inspection::operators::shape_template_match::authoring_shape::{
        AuthoringValues, matching, preprocess, template,
    };
}

pub mod app_controller;
pub mod application;
pub mod camera;
pub mod config;
pub mod frame_store;
pub mod runtime;
pub mod scheme;

/// Composition-only ownership boundary. GUI code must not depend on this module.
#[doc(hidden)]
pub mod composition {
    pub use crate::app_controller::actor::{
        AppControllerShutdownDependencies, CameraSessionDependencies, spawn_app_controller,
    };
    pub use crate::application::authoring::{
        AuthoringContext, AuthoringPreparationFailure, AuthoringService, PreparedColorAuthoring,
        PreparedShapeAuthoring,
    };
}

/// Non-default support for cross-crate transition tests.
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_support {
    pub use crate::app_controller::actor::ShutdownStage;
    pub use crate::application::editing::StoredCandidate;
    pub use crate::application::runtime::fake_application_port;
    pub use crate::camera::fake::*;
}
