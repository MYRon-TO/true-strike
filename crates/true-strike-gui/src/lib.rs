//! Iced GUI over the stable domain and application boundaries.
#![allow(clippy::enum_variant_names)]

#[cfg(test)]
pub(crate) use true_strike_application::config;
pub(crate) use true_strike_application::inspection;
pub(crate) use true_strike_application::{
    app_controller, application, camera, frame_store, scheme,
};
pub(crate) use true_strike_domain as domain;
pub(crate) use true_strike_domain::execution_contracts;

#[cfg(any(test, feature = "test-support"))]
pub(crate) use true_strike_application::builtin_operators;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use true_strike_application::shape;

mod gui;

pub use gui::run;

/// Result returned by the GUI event loop.
pub type RunResult = iced::Result;

/// Bounded non-default harness for bin-owned GUI composition scenarios.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use std::{future::Future, pin::Pin, sync::Arc};

    use true_strike_application::{
        application::runtime::ApplicationPort, camera::fake::FakeBarrier,
    };

    pub struct CompositionFixture {
        pub application: ApplicationPort,
        pub camera_barrier: FakeBarrier,
    }

    pub type ScenarioFuture = Pin<Box<dyn Future<Output = CompositionFixture> + Send>>;
    pub type ScenarioLauncher = Arc<dyn Fn() -> ScenarioFuture + Send + Sync>;

    pub use crate::gui::{
        app_controller_mode_bridge_without_camera_id_sends_no_command_and_shows_notice,
        begin_new_shape_resets_stale_existing_values_once_to_production_defaults,
        cancel_in_flight_new_shape_restores_authority_and_drops_late_success_and_failure,
        cancel_new_shape_candidate_preview_uses_the_same_immediate_authoritative_restore,
        cancel_new_shape_immediately_restores_selected_authoritative_form_and_provenance,
        color_insert_actual_modified_and_refresh_orders_select_authoritative_stage_id,
        confirm_shape_candidate_message_dispatches_exactly_one_mutation_task,
        existing_shape_roi_messages_dispatch_to_local_form_without_mutation,
        new_color_candidate_is_applied_only_to_the_insert_form,
        new_shape_insert_failure_allows_explicit_retry_and_view_cancel_clears_everything,
    };
}
