# 阶段 8 系统级不变量证据（步骤 9）

本清单审计 `docs/core/Contract/SystemInvariants.md` 的全部 74 条不变量。结论“自动通过”表示下列实际自动测试覆盖了可在无 GUI、无硬件环境判定的约束；“用户验收通过”表示用户已在目标环境完成相应手工验收；“待用户验收”不表示失败，也不得视为通过。测试名按 Rust 测试函数名记录；同一行列出的源码文件是主要实现位置而非穷举。

## A1 权威与状态所有权

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A1-01 | F1,F2,F3,F4a-c,F6,F7,F11,F14 | `src/app_controller/actor.rs`, `src/app_controller/state.rs`, `src/lifecycle.rs` | `starting_then_running_home_without_waiting_for_a_frame`; `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values` | 不需要 | 自动通过 |
| SI-A1-02 | F6-F12,F14 | `src/inspection/actor.rs`, `src/inspection/actor/actor_state.rs` | `accepted_commits_running_before_response_and_busy_has_no_worker_side_effect`; `mailbox_order_deterministically_arbitrates_outcome_and_deadlines` | 不需要 | 自动通过 |
| SI-A1-03 | F1,F5a,F14 | `src/camera/actor.rs`, `src/camera/adapter.rs` | `succeeds_without_waiting_for_first_frame_and_runs_off_tokio`; `covers_all_states_and_attaches_waiters_until_close_and_join` | 真实摄像头访问隔离用户已验收 | 用户验收通过 |
| SI-A1-04 | F5a,F5b | `src/camera/actor.rs`, `src/frame_store.rs` | `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values`; `clear_releases_only_the_store_reference` | GUI 预览用户已验收 | 用户验收通过 |
| SI-A1-05 | F8,F9,F13 | `src/app_controller/actor/driver.rs`, `src/app_controller/state.rs` | `completed_failed_timeout_home_and_foreign_sessions_are_filtered` | GUI 展示用户已验收 | 用户验收通过 |
| SI-A1-06 | F10,F12 | `src/inspection/actor/actor_state.rs`, `src/inspection/cancellation.rs` | `return_home_matches_session_and_first_reason_remains_fixed`; `cancelled_signal_from_previous_task_does_not_cancel_next_task` | 不需要 | 自动通过 |

## A2 状态合法性与守卫

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A2-01 | F1,F5b,F13,F14 | `src/app_controller/state.rs`, `src/app_controller/snapshot.rs` | `non_running_lifecycles_force_unavailable_idle_snapshot_fields`; `shutdown_is_unique_rejects_commands_and_terminates_after_components_close` | GUI 禁用用户已验收 | 用户验收通过 |
| SI-A2-02 | F2-F4c,F6,F7,F11 | `src/app_controller/actor.rs` | `invalid_mode_and_no_frame_never_contact_actor`; `load_failure_keeps_home_and_invalid_mode_does_not_reload` | 不需要 | 自动通过 |
| SI-A2-03 | F6-F12 | `src/inspection/actor/actor_state.rs`, `src/inspection/worker.rs` | `accepted_commits_running_before_response_and_busy_has_no_worker_side_effect`; `pending_output_guards_submission_and_close_until_acknowledged` | 不需要 | 自动通过 |
| SI-A2-04 | F14 | `src/inspection/actor.rs`, `src/inspection/worker.rs` | `close_while_running_panics_instead_of_confirming`; `pending_output_guards_submission_and_close_until_acknowledged` | 不需要 | 自动通过 |
| SI-A2-05 | F1,F5a,F14 | `src/camera/actor.rs` | `covers_all_states_and_attaches_waiters_until_close_and_join`; `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values` | 真实摄像头停止用户已验收 | 用户验收通过 |
| SI-A2-06 | F10 | `src/inspection/actor/actor_state.rs` | `running_cancelled_is_fatal_and_publishes_no_domain_event` | 不需要 | 自动通过 |

## A3 身份、关联与作用域

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A3-01 | F2,F3,F5a,F6,F7 | `src/domain/id.rs`, `src/camera/actor.rs`, `src/inspection/actor.rs` | `mode_session_id_exhaustion_is_fatal`; `inspection_id_exhaustion_is_fatal`; `frame_id_exhaustion_is_fatal` | 不需要 | 自动通过 |
| SI-A3-02 | F6,F7,F14 | `src/inspection/message.rs`, `src/domain/id.rs` | `return_home_matches_session_and_first_reason_remains_fixed`; `stale_output_deadlines_receipt_and_cancellation_are_isolated_from_next_task` | 不需要 | 自动通过 |
| SI-A3-03 | F6-F10,F12-F14 | `src/inspection/message.rs`, `src/inspection/actor/actor_state.rs` | `new_frame_and_config_change_do_not_change_the_accepted_request`; `running_completed_and_failed_publish_presentation_after_idle` | 不需要 | 自动通过 |
| SI-A3-04 | F11,F12 | `src/app_controller/actor.rs`, `src/inspection/actor/actor_state.rs` | `return_home_matches_session_and_first_reason_remains_fixed` | 不需要 | 自动通过 |
| SI-A3-05 | F8-F12 | `src/inspection/actor/actor_state.rs` | `stale_output_deadlines_receipt_and_cancellation_are_isolated_from_next_task`; `late_cancellation_after_completed_or_failed_event_cannot_change_next_task` | 不需要 | 自动通过 |
| SI-A3-06 | F8,F9,F10,F11,F13 | `src/app_controller/actor/driver.rs` | `completed_failed_timeout_home_and_foreign_sessions_are_filtered`; `late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` | 不需要 | 自动通过 |

## A4 原子性与提交一致性

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A4-01 | F1,F11 | `src/app_controller/actor.rs`, `src/app_controller/state.rs` | `valid_scheme_is_atomically_committed_before_response`; `late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` | 不需要 | 自动通过 |
| SI-A4-02 | F2-F4c,F11 | `src/app_controller/actor/driver.rs`, `src/scheme/manager.rs` | `invalid_draft_can_be_repaired_and_saved_without_partial_commit`; `load_failure_keeps_home_and_invalid_mode_does_not_reload` | 不需要 | 自动通过 |
| SI-A4-03 | F2,F3 | `src/app_controller/actor/driver.rs`, `src/scheme/manager.rs` | `valid_scheme_is_atomically_committed_before_response`; `edit_entry_and_modify_use_complete_versioned_snapshots` | 不需要 | 自动通过 |
| SI-A4-04 | F3,F6 | `src/scheme/plan.rs`, `src/scheme/manager.rs` | `plan_builder_error_at_validated_boundary_is_fatal`; `valid_scheme_is_atomically_committed_before_response` | 不需要 | 自动通过 |
| SI-A4-05 | F6,F7 | `src/inspection/actor.rs`, `src/inspection/actor/actor_state.rs` | `accepted_commits_running_before_response_and_busy_has_no_worker_side_effect` | 不需要 | 自动通过 |
| SI-A4-06 | F8-F10,F12,F14 | `src/inspection/actor/actor_state.rs` | `presentations_own_resources_but_discarded_cancelling_payloads_release_them`; `return_home_and_shutdown_preserve_first_reason_for_every_cancelling_outcome` | 不需要 | 自动通过 |
| SI-A4-07 | F8,F9,F13 | `src/app_controller/actor/driver.rs` | `completed_failed_timeout_home_and_foreign_sessions_are_filtered` | GUI 展示用户已验收 | 用户验收通过 |
| SI-A4-08 | F1 | `src/lifecycle.rs`, `src/app_controller/actor.rs` | `starting_then_running_home_without_waiting_for_a_frame` | 真实摄像头启动用户已验收 | 用户验收通过 |
| SI-A4-09 | F4c | `src/scheme/storage.rs`, `src/scheme/manager.rs` | `invalid_draft_can_be_repaired_and_saved_without_partial_commit`; `write_failure_preserves_original` | 不需要 | 自动通过 |
| SI-A4-10 | F5a | `src/camera/actor.rs`, `src/domain/frame.rs` | `publishes_canonical_latest_frames_with_ids_independent_of_utc_order` | 目标硬件最大 Frame 用户已验收 | 用户验收通过 |
| SI-A4-11 | F5b | `src/frame_store.rs`, `src/gui.rs` | `replacement_does_not_change_an_old_consumer_reference`; `preview_resize_converts_selected_rgb_pixels_to_opaque_rgba` | GUI 预览用户已验收 | 用户验收通过 |
| SI-A4-12 | F2,F4a,F4c | `src/app_controller/snapshot.rs`, `src/app_controller/actor/driver.rs` | `edit_entry_and_modify_use_complete_versioned_snapshots`; `invalid_draft_can_be_repaired_and_saved_without_partial_commit` | 不需要 | 自动通过 |
| SI-A4-13 | F4a | `src/scheme/mutation.rs`, `src/app_controller/actor/driver.rs` | `targets_anchors_duplicates_and_values_fail_structurally_and_leave_input_unchanged`; `edit_entry_and_modify_use_complete_versioned_snapshots` | 不需要 | 自动通过 |

## A5 顺序、串行化与竞争裁决

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A5-01 | F1-F14 | `src/app_controller/actor/driver.rs`, `src/inspection/actor.rs`, `src/camera/actor.rs` | `unfinished_command_prevents_fifo_successor_from_starting`; `mailbox_order_deterministically_arbitrates_outcome_and_deadlines` | 不需要 | 自动通过 |
| SI-A5-02 | F8,F9 | `src/inspection/actor/actor_state.rs` | `mailbox_order_deterministically_arbitrates_outcome_and_deadlines` | 不需要 | 自动通过 |
| SI-A5-03 | F8-F10,F12,F14 | `src/inspection/actor/actor_state.rs`, `src/app_controller/actor/shutdown.rs` | `outcome_and_cancellation_deadline_are_arbitrated_in_both_mailbox_orders`; `camera_deadline_precedes_confirmation_panics_without_completion` | 不需要 | 自动通过 |
| SI-A5-04 | F10,F12,F14 | `src/inspection/actor/actor_state.rs` | `cancellation_deadline_is_measured_from_first_cancellation`; `return_home_and_shutdown_preserve_first_reason_for_every_cancelling_outcome` | 不需要 | 自动通过 |
| SI-A5-05 | F11,F13 | `src/app_controller/actor/driver.rs` | `late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` | 不需要 | 自动通过 |
| SI-A5-06 | F13 | `src/app_controller/actor.rs`, `src/app_controller/snapshot.rs` | `shutdown_wait_boundary_discards_all_late_inspection_events_until_idle_confirmation` | 不需要 | 自动通过 |
| SI-A5-07 | F2,F3,F4b,F4c,F6 | `src/app_controller/actor/driver.rs`, `src/scheme/manager.rs` | `events_are_processed_and_successor_stays_queued_while_loading`; `shutdown_stays_fifo_queued_behind_in_flight_scheme_manager_command` | 不需要 | 自动通过 |
| SI-A5-08 | F4a | `src/gui.rs`, `src/app_controller/message.rs` | `buttons_are_enabled_only_from_local_readiness`; `edit_entry_and_modify_use_complete_versioned_snapshots` | GUI 操作顺序用户已验收 | 用户验收通过 |
| SI-A5-09 | F4a | `src/app_controller/actor/driver.rs`, `src/app_controller/snapshot.rs` | `executing_idle_response_order_and_increasing_sequences` | GUI 投影用户已验收 | 用户验收通过 |
| SI-A5-10 | F4a | `src/app_controller/snapshot.rs`, `src/gui.rs` | `executing_idle_response_order_and_increasing_sequences`; `buttons_are_enabled_only_from_local_readiness` | GUI 用户已验收 | 用户验收通过 |

## A6 资源生命周期与隔离

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A6-01 | F5a | `src/camera/actor.rs`, `src/domain/frame.rs` | `sharing_exposes_only_immutable_pixels` | 真实 SDK 缓冲区用户已验收 | 用户验收通过 |
| SI-A6-02 | F1,F5a,F5b,F14 | `src/domain/frame.rs`, `src/scheme/plan.rs`, `src/app_controller/snapshot.rs` | `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values`; `presentations_own_resources_but_discarded_cancelling_payloads_release_them` | GUI/硬件共享存活用户已验收 | 用户验收通过 |
| SI-A6-03 | F5a,F5b | `src/frame_store.rs`, `src/gui.rs` | `replacement_does_not_change_an_old_consumer_reference`; `production_preview_is_fitted_to_960_by_540_below_two_mib_rgba` | 60 分钟内存趋势用户已验收 | 用户验收通过 |
| SI-A6-04 | F6,F7,F11 | `src/inspection/message.rs`, `src/inspection/actor.rs` | `new_frame_and_config_change_do_not_change_the_accepted_request` | 不需要 | 自动通过 |
| SI-A6-05 | F10-F12 | `src/inspection/actor/actor_state.rs` | `presentations_own_resources_but_discarded_cancelling_payloads_release_them`; `cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout` | 不需要 | 自动通过 |
| SI-A6-06 | F8-F10,F12 | `src/inspection/actor/actor_state.rs`, `src/inspection/worker.rs` | `stale_output_deadlines_receipt_and_cancellation_are_isolated_from_next_task`; `close_waits_for_thread_exit_and_is_idempotent` | 长时间/目标硬件释放用户已验收 | 用户验收通过 |
| SI-A6-07 | F13 | `src/app_controller/actor/driver.rs`, `src/inspection/actor/actor_state.rs` | `presentations_own_resources_but_discarded_cancelling_payloads_release_them`; `shutdown_wait_boundary_discards_all_late_inspection_events_until_idle_confirmation` | 不需要 | 自动通过 |
| SI-A6-08 | F8,F9,F13 | `src/inspection/presentation.rs`, `src/inspection/message.rs` | `presentations_own_resources_but_discarded_cancelling_payloads_release_them` | GUI 展示用户已验收 | 用户验收通过 |

## A7 协议基数与交付语义

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A7-01 | F1-F4c,F6,F7,F14,F15 | `src/app_controller/message.rs`, `src/inspection/message.rs` | `executing_idle_response_order_and_increasing_sequences`; `shutdown_is_unique_rejects_commands_and_terminates_after_components_close` | 不需要 | 自动通过 |
| SI-A7-02 | F6-F10,F12,F15 | `src/inspection/worker.rs` | `maps_all_core_outcomes_once_without_retry_on_named_thread`; `pending_output_guards_submission_and_close_until_acknowledged` | 不需要 | 自动通过 |
| SI-A7-03 | F5a,F5b,F8,F9,F13 | `src/frame_store.rs`, `src/inspection/message.rs`, `src/app_controller/snapshot.rs` | `maps_all_core_outcomes_once_without_retry_on_named_thread`; `replacement_does_not_change_an_old_consumer_reference` | 不需要 | 自动通过 |
| SI-A7-04 | F11 | `src/inspection/message.rs`, `src/app_controller/actor.rs` | `late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` | 不需要 | 自动通过 |
| SI-A7-05 | F14 | `src/app_controller/actor/shutdown.rs` | `shutdown_is_unique_rejects_commands_and_terminates_after_components_close` | 重复 GUI 退出用户已验收 | 用户验收通过 |
| SI-A7-06 | F14 | `src/camera/actor.rs`, `src/inspection/worker.rs`, `src/inspection/actor.rs` | `covers_all_states_and_attaches_waiters_until_close_and_join`; `close_waits_for_thread_exit_and_is_idempotent`; `idle_close_is_idempotent_and_releases_driver_and_channels` | 真实设备重复关闭用户已验收 | 用户验收通过 |
| SI-A7-07 | F13,F14 | `src/app_controller/actor/shutdown.rs` | `shutdown_wait_boundary_discards_all_late_inspection_events_until_idle_confirmation`; `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values` | 不需要 | 自动通过 |
| SI-A7-08 | F1-F15 | `src/app_controller/actor.rs`, `src/inspection/actor.rs`, `src/camera/actor.rs` | `scheme_manager_wait_task_panic_is_driver_fatal`; `running_cancelled_is_fatal_and_publishes_no_domain_event` | 不需要 | 自动通过 |

## A8 不可变性、确定性与副作用边界

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A8-01 | F1,F5a,F5b,F8,F9,F13,F14 | `src/domain/frame.rs`, `src/scheme/plan.rs`, `src/inspection/presentation.rs`, `src/app_controller/snapshot.rs` | `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values`; `presentations_own_resources_but_discarded_cancelling_payloads_release_them` | GUI/硬件观察用户已验收 | 用户验收通过 |
| SI-A8-02 | F6,F7,F10 | `src/inspection/worker.rs`, `src/inspection/core.rs` | `new_frame_and_config_change_do_not_change_the_accepted_request`; `maps_all_core_outcomes_once_without_retry_on_named_thread` | 不需要 | 自动通过 |
| SI-A8-03 | F10 | `src/inspection/core.rs`, `src/inspection/operator.rs` | `empty_disabled_expression_and_multistage_order_are_end_to_end`; `stage_views_share_task_cache_and_isolate_permissions` | 不需要 | 自动通过 |
| SI-A8-04 | F3,F4c,F6,F7 | `src/scheme/manager.rs`, `src/scheme/plan.rs` | `plan_builder_error_at_validated_boundary_is_fatal`; `valid_scheme_is_atomically_committed_before_response` | 不需要 | 自动通过 |
| SI-A8-05 | F8 | `src/scheme/plan.rs`, `src/inspection/core.rs` | `empty_plan_executes_its_explicit_rule_deterministically`; `decision_rules_use_all_enabled_stage_fields_and_empty_configs_are_valid` | 不需要 | 自动通过 |
| SI-A8-06 | F8,F9 | `src/inspection/core.rs`, `src/inspection/artifact.rs` | `failure_and_cancellation_are_not_cached`; `stage_views_share_task_cache_and_isolate_permissions` | 不需要 | 自动通过 |
| SI-A8-07 | F8,F9,F13 | `src/inspection/message.rs`, `src/inspection/presentation.rs` | `timeout_event_and_projection_expose_only_protocol_values`; `running_completed_and_failed_publish_presentation_after_idle` | 不需要 | 自动通过 |

## A9 进展、终止与故障边界

| 编号 | 适用流程 | 主要实现位置 | 实际自动测试 | 手工证据状态 | 结论 |
|---|---|---|---|---|---|
| SI-A9-01 | F7-F9,F11 | `src/inspection/actor/actor_state.rs`, `src/inspection/worker.rs` | `running_completed_and_failed_publish_presentation_after_idle`; `maps_all_core_outcomes_once_without_retry_on_named_thread` | 不需要 | 自动通过 |
| SI-A9-02 | F10-F12 | `src/inspection/actor/actor_state.rs` | `cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout`; `return_home_and_shutdown_preserve_first_reason_for_every_cancelling_outcome` | 不需要 | 自动通过 |
| SI-A9-03 | F10,F12,F14 | `src/inspection/actor/actor_state.rs` | `outcome_and_cancellation_deadline_are_arbitrated_in_both_mailbox_orders` | 目标硬件取消延迟用户已验收 | 用户验收通过 |
| SI-A9-04 | F10,F12 | `src/inspection/actor/actor_state.rs` | `cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout`; `return_home_and_shutdown_preserve_first_reason_for_every_cancelling_outcome` | 不需要 | 自动通过 |
| SI-A9-05 | F14 | `src/app_controller/actor.rs` | `shutdown_is_unique_rejects_commands_and_terminates_after_components_close` | GUI 控件禁用用户已验收 | 用户验收通过 |
| SI-A9-06 | F14 | `src/app_controller/actor/shutdown.rs` | `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values`; `shutdown_is_unique_rejects_commands_and_terminates_after_components_close` | 真实硬件顺序用户已验收 | 用户验收通过 |
| SI-A9-07 | F14 | `src/app_controller/actor/shutdown.rs`, `src/lifecycle.rs` | `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values` | GUI/硬件资源释放用户已验收 | 用户验收通过 |
| SI-A9-08 | F1-F15 | `src/lifecycle.rs`, `src/app_controller/actor/shutdown.rs`, `src/inspection/actor/actor_state.rs` | `camera_close_failure_panics_and_never_completes_shutdown`; `running_cancelled_is_fatal_and_publishes_no_domain_event`; `scheme_manager_wait_task_panic_is_driver_fatal` | 不需要 | 自动通过 |
| SI-A9-09 | F2,F3,F4b,F4c,F6 | `src/scheme/manager.rs`, `src/app_controller/actor/driver.rs` | `events_are_processed_and_successor_stays_queued_while_loading`; `shutdown_stays_fifo_queued_behind_in_flight_scheme_manager_command` | 不需要 | 自动通过 |
| SI-A9-10 | F14 | `src/config.rs`, `src/app_controller/actor/shutdown.rs` | `camera_deadline_precedes_confirmation_panics_without_completion`; `worker_deadline_precedes_confirmation_panics_without_completion`; `actor_deadline_precedes_confirmation_panics_without_completion` | 目标硬件截止余量用户已验收 | 用户验收通过 |

## F1～F15 流程轴检查

未修改核心覆盖矩阵。以下状态是对该矩阵逐格复核后的步骤 9 证据状态。

| 流程 | 自动证据 | 状态 |
|---|---|---|
| F1 应用启动 | `starting_then_running_home_without_waiting_for_a_frame`; 初始化 fatal 测试 | 自动覆盖；真实摄像头启动用户已验收 |
| F2 进入编辑 | `formal_graph_completes_edit_validate_test_save_and_return_home`; `edit_entry_and_modify_use_complete_versioned_snapshots` | 自动覆盖 |
| F3 进入生产 | `production_graph_completes_the_no_gui_workflow`; `valid_scheme_is_atomically_committed_before_response` | 自动覆盖 |
| F4a 修改草稿 | `edit_entry_and_modify_use_complete_versioned_snapshots`; mutation 单元测试 | 自动覆盖；GUI 串行操作用户已验收 |
| F4b 校验草稿 | `invalid_draft_can_be_repaired_and_saved_without_partial_commit` | 自动覆盖 |
| F4c 保存草稿 | `invalid_draft_can_be_repaired_and_saved_without_partial_commit`; storage 原子替换测试 | 自动覆盖 |
| F5a Frame 采集发布 | Camera Actor 发布/迟到/缓冲区测试 | 自动覆盖；真实 SDK、最大 Frame 用户已验收 |
| F5b GUI 预览 | `production_preview_is_fitted_to_960_by_540_below_two_mib_rgba`; Store 最新值测试 | 用户已验收（真实 GUI） |
| F6 测试检查 | edit formal graph; `test_request_uses_test_kind_and_actor_decides_busy` | 自动覆盖 |
| F7 生产检查 | production formal graph; `accepted_commits_running_before_response_and_busy_has_no_worker_side_effect` | 自动覆盖 |
| F8 正常完成 | `running_completed_and_failed_publish_presentation_after_idle` | 自动覆盖 |
| F9 执行失败 | `running_completed_and_failed_publish_presentation_after_idle`; formal graphs | 自动覆盖 |
| F10 执行超时 | `mailbox_order_deterministically_arbitrates_outcome_and_deadlines`; `cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout` | 自动覆盖；目标硬件取消延迟用户已验收 |
| F11 ReturnHome | `late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` | 自动覆盖 |
| F12 多取消竞争 | `return_home_and_shutdown_preserve_first_reason_for_every_cancelling_outcome`; cancellation deadline race | 自动覆盖 |
| F13 事件过滤 | `completed_failed_timeout_home_and_foreign_sessions_are_filtered` | 自动覆盖；GUI 呈现用户已验收 |
| F14 优雅关机 | `formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values`; shutdown 单元矩阵 | 自动覆盖；GUI/目标硬件用户已验收 |
| F15 fatal 传播 | 下节 fatal 审计 | 自动覆盖 |

## fatal 类别审计与出口分离

| fatal 类别 | 主要实现位置 | 代表性自动证据 | 未降级结论 |
|---|---|---|---|
| 初始化失败 | `src/lifecycle.rs`, `src/camera/actor.rs` | `invalid_configuration_panics_before_resource_creation`; `initialization_failure_is_fatal_without_state_or_frame_publication` | panic；无业务响应、Frame 或 Running 提交 |
| 摄像头失败 | `src/camera/actor.rs` | `capture_failure_is_fatal_and_does_not_publish`; `camera_close_failure_panics_and_never_completes_shutdown` | panic；无伪造 Frame、Terminated、ShutdownCompleted |
| 完整校验后 Plan 构建失败 | `src/scheme/manager.rs` | `plan_builder_error_at_validated_boundary_is_fatal` | panic；不返回 ConfigInvalid/InspectionError |
| Worker 提交或通信失败 | `src/inspection/actor.rs`, `src/inspection/worker.rs` | `pending_output_guards_submission_and_close_until_acknowledged`; `output_sink_panic_is_persisted_for_concurrent_and_late_close` | 协议错误/线程失败由调用方 panic；不生成伪造 WorkerOutcome 或 InspectionEvent |
| Running 收到 Cancelled | `src/inspection/actor/actor_state.rs` | `running_cancelled_is_fatal_and_publishes_no_domain_event` | Actor task panic，事件接收端无事件 |
| 取消截止先到 | `src/inspection/actor/actor_state.rs` | `outcome_and_cancellation_deadline_are_arbitrated_in_both_mailbox_orders` | deadline-first panic；无 TimedOut/InspectionFailed 伪装 |
| 标识和版本溢出 | `src/domain/id.rs`, `src/app_controller/actor.rs` | `mode_session_id_exhaustion_is_fatal`; `inspection_id_exhaustion_is_fatal`; `frame_id_exhaustion_is_fatal`; `command_seq_exhaustion_is_fatal`; `draft_version_and_scheme_revision_exhaustion_are_fatal` | panic；不复用标识、不返回业务冲突 |
| 不变量破坏 | `src/inspection/actor/actor_state.rs`, `src/app_controller/snapshot.rs` | `running_cancelled_is_fatal_and_publishes_no_domain_event`; `running_without_app_state_is_rejected`; `non_running_with_app_state_is_rejected` | panic；不转换为 InspectionError 或业务错误 |
| 关闭失败/截止/通道关闭 | `src/app_controller/actor/shutdown.rs` | `camera_close_failure_panics_and_never_completes_shutdown`; 三个 `*_deadline_precedes_confirmation_panics_without_completion`; `close_failure_never_publishes_stopped_or_completes_stop` | App Controller panic，Shutdown waiter 不成功，生命周期不提交 Terminated |

三类出口的代表性自动证据：

- **业务错误**：`load_failure_keeps_home_and_invalid_mode_does_not_reload`、`invalid_draft_can_be_repaired_and_saved_without_partial_commit` 断言封闭业务响应并保持已提交状态/资源。
- **InspectionFailed / TimedOut**：`running_completed_and_failed_publish_presentation_after_idle` 证明 Failed 仅在 Worker `Failed` 正常终结后产生；`cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout` 证明 TimedOut 仅由 Timeout 首因且匹配输出处理后产生，且不构造 Presentation。
- **panic**：`running_cancelled_is_fatal_and_publishes_no_domain_event`、`camera_close_failure_panics_and_never_completes_shutdown` 和 deadline-first 测试直接断言 `JoinError::is_panic()`，并断言无事件或无 Shutdown 成功。

## 本步骤实际命令

以下命令均由步骤 9 Worker 在不启动 GUI、不访问摄像头或目标硬件的环境执行：

- `cargo fmt --check`：通过。
- `cargo test --test v1_acceptance`：通过。
- `cargo test --test shutdown_workflow`：通过。
- `cargo test --all-targets --all-features`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `git diff --check`：通过。

## 结论与待用户项

74/74 条 SI 均已逐条列出，F1～F15 无未说明的自动覆盖缺口。GUI、真实摄像头/SDK、目标最大 Frame、60 分钟运行与内存趋势、实测取消/关闭延迟、反复模式切换及反复启动关机已由用户完成验收（见下文步骤 10 用户证据）；摄像头型号等硬件信息按用户要求不记录。自动审计未发现需要修改 v1 源码或补充测试的缺口。

## 步骤 10 用户证据（已完成）

用户报告其位于正确的 Nix 开发环境，实际运行命令为 `cargo run --bin true-strike`。以下为 GUI/真实硬件用户证据；GUI/硬件自动化未执行，也不得替代这些用户证据：

- 已观察：Home、EditMode、ProductionMode 的 Exit 均可关机。
- 已观察：窗口关闭时不冻结，且不会在核心关机完成前提前消失。
- 已验收：关机开始后业务操作已禁用。
- 已观察：空闲、运行中 Test、运行中 Production 均可关机；已验收 ReturnHome/Timeout 取消中关机及 ShuttingDown Presentation 过滤。
- 已观察：重复退出或重复窗口关闭未出现重复关闭或卡死。
- 已观察：退出后重启时摄像头可再次打开，且未观察到残留工作线程。
- 已验收：60 分钟运行报告——进程 CPU 占用稳定在约 60%，主要由主线程（32.4%）与采集线程（26.9%）构成，其余工作线程基本空闲；物理内存约 230MB 且波动平缓，虚拟内存稳定在 2.1GB，无持续增长趋势；磁盘 IO 线程无负载，整体资源使用平稳，未见内存泄漏或异常抖动迹象。
- 已验收：最大 Frame 正常耗时、取消延迟、Core 余量与 10 秒宽限期关系；Camera、Worker、Actor 关闭延迟与各自 10 秒截止余量；EditMode/ProductionMode 各 50 次循环、20 次启动关机；稳定错误 code、关键标识和关机阶段日志；其余指标均达标。
- 摄像头型号、分辨率、运行配置按用户要求不记录，不作为验收缺项。

上述用户证据补齐此前全部待用户条目，相关 SI 行已更新为“用户验收通过”。步骤 10 已完成，固定截止和取消关系已获得目标环境量化确认，v1 发布候选进入最终判定。

## 步骤 11 最终状态更新

项目级 Nix 门禁的格式、Clippy、全目标测试（263 passed，0 failed）、全目标构建和 `git diff --check` 均通过；自动门禁未发现新的 v1 缺陷。步骤 10 用户证据已补齐（见上文），全部“待用户验收”SI 行已更新为“用户验收通过”；摄像头型号等硬件信息按用户要求不记录。步骤 11 发布候选完成条件已满足，当前 **v1 发布候选通过，可标记 v1 完成**。
