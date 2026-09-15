use true_strike_bin::test_support::gui_scenario_launcher;
use true_strike_gui::test_support as scenarios;

macro_rules! gui_composition_scenario {
    ($name:ident) => {
        #[tokio::test]
        async fn $name() {
            scenarios::$name(&gui_scenario_launcher()).await;
        }
    };
}

gui_composition_scenario!(confirm_shape_candidate_message_dispatches_exactly_one_mutation_task);
gui_composition_scenario!(
    new_shape_insert_failure_allows_explicit_retry_and_view_cancel_clears_everything
);
gui_composition_scenario!(
    color_insert_actual_modified_and_refresh_orders_select_authoritative_stage_id
);
gui_composition_scenario!(existing_shape_roi_messages_dispatch_to_local_form_without_mutation);
gui_composition_scenario!(begin_new_shape_resets_stale_existing_values_once_to_production_defaults);
gui_composition_scenario!(
    cancel_new_shape_immediately_restores_selected_authoritative_form_and_provenance
);
gui_composition_scenario!(
    cancel_new_shape_candidate_preview_uses_the_same_immediate_authoritative_restore
);
gui_composition_scenario!(
    cancel_in_flight_new_shape_restores_authority_and_drops_late_success_and_failure
);
gui_composition_scenario!(new_color_candidate_is_applied_only_to_the_insert_form);
gui_composition_scenario!(
    app_controller_mode_bridge_without_camera_id_sends_no_command_and_shows_notice
);
