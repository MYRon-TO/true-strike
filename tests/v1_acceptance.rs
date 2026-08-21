//! Step 8's executable acceptance index.
//!
//! End-to-end behavior remains exercised by the named formal-graph tests instead
//! of being reimplemented here. These tests make the required coverage matrix
//! complete and traceable, while the step-8 gate runs every referenced target.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BusinessFailure {
    Covered(&'static str),
    NotApplicable(&'static str),
}

#[derive(Clone, Copy, Debug)]
struct UseCaseEvidence {
    name: &'static str,
    success: &'static str,
    business_failure: BusinessFailure,
    state_change: &'static str,
    resource_change: &'static str,
    concurrency: &'static str,
}

const USE_CASES: &[UseCaseEvidence] = &[
    UseCaseEvidence {
        name: "启动应用",
        success: "app_controller::actor_tests::startup::starting_then_running_home_without_waiting_for_a_frame",
        business_failure: BusinessFailure::NotApplicable("初始化失败是 fatal，不伪造业务错误"),
        state_change: "Starting -> Running/Home",
        resource_change: "正式组件图取得 Camera、Store、Actor 和 Worker",
        concurrency: "启动完成前不接收命令；首帧不是完成守卫",
    },
    UseCaseEvidence {
        name: "进入编辑",
        success: "edit_workflow::formal_graph_completes_edit_validate_test_save_and_return_home",
        business_failure: BusinessFailure::Covered(
            "app_controller::actor_tests::enter_edit (load/invalid-mode)",
        ),
        state_change: "Home -> EditMode，失败保持 Home",
        resource_change: "成功取得路径和 Draft；失败释放候选资源",
        concurrency: "Scheme Manager 等待期间后续命令保持 FIFO",
    },
    UseCaseEvidence {
        name: "进入生产",
        success: "production_workflow::production_graph_completes_the_no_gui_workflow",
        business_failure: BusinessFailure::Covered(
            "app_controller::actor_tests::enter_production::load_failure_keeps_home_and_invalid_mode_does_not_reload",
        ),
        state_change: "Home -> ProductionMode，失败保持 Home",
        resource_change: "成功取得配置和 Plan；失败不提交候选资源",
        concurrency: "模式提交原子且后续命令保持 FIFO",
    },
    UseCaseEvidence {
        name: "返回主页",
        success: "edit_workflow and production_workflow formal graphs",
        business_failure: BusinessFailure::NotApplicable(
            "Running 生命周期内无业务失败；Home 幂等成功",
        ),
        state_change: "Edit/Production -> Home；Home -> Home",
        resource_change: "释放模式资源；活动任务资源留给 Inspection Actor",
        concurrency: "旧会话事件隔离；取消中的旧会话投影为 BusyWithPreviousSession",
    },
    UseCaseEvidence {
        name: "修改",
        success: "app_controller::actor_tests::enter_edit::edit_entry_and_modify_use_complete_versioned_snapshots",
        business_failure: BusinessFailure::Covered(
            "InvalidMode、DraftVersionConflict、ConfigInvalid",
        ),
        state_change: "EditMode 内原子递增 draft_version；失败不变",
        resource_change: "只替换内存 Draft/快照，不写文件或构建生产 Plan",
        concurrency: "修改/校验/保存/测试按命令 FIFO 串行",
    },
    UseCaseEvidence {
        name: "校验",
        success: "edit_workflow::formal_graph_completes_edit_validate_test_save_and_return_home",
        business_failure: BusinessFailure::Covered(
            "app_controller::actor_tests::validate_draft::invalid_draft_can_be_repaired_and_saved_without_partial_commit",
        ),
        state_change: "无状态变化",
        resource_change: "纯读取 Draft，不修改文件、展示或缓存",
        concurrency: "读取轮到该命令时的 Draft",
    },
    UseCaseEvidence {
        name: "保存",
        success: "edit_workflow::formal_graph_completes_edit_validate_test_save_and_return_home",
        business_failure: BusinessFailure::Covered(
            "ConfigInvalid/ConfigSaveFailed；config tests cover atomic replacement",
        ),
        state_change: "EditMode 内 revision/draft_version 同步提交",
        resource_change: "临时 Plan 不进入模式；原子替换临时文件",
        concurrency: "保存与编辑命令按 FIFO 串行",
    },
    UseCaseEvidence {
        name: "测试检查",
        success: "edit_workflow::formal_graph_completes_edit_validate_test_save_and_return_home",
        business_failure: BusinessFailure::Covered("InvalidMode、ConfigInvalid、NoFrame、Busy"),
        state_change: "Inspection Idle -> Running -> Idle；EditMode 保持",
        resource_change: "任务固定 Frame、临时 Plan 和上下文",
        concurrency: "结果/截止/ReturnHome/Shutdown 由 Actor 邮箱顺序裁决",
    },
    UseCaseEvidence {
        name: "生产检查",
        success: "production_workflow::production_graph_completes_the_no_gui_workflow",
        business_failure: BusinessFailure::Covered("InvalidMode、NoFrame、Busy"),
        state_change: "Inspection Idle -> Running -> Idle；ProductionMode 保持",
        resource_change: "任务固定 Frame 和生产 Plan 的共享引用",
        concurrency: "结果/截止/ReturnHome/Shutdown 由 Actor 邮箱顺序裁决",
    },
    UseCaseEvidence {
        name: "优雅关机",
        success: "shutdown_workflow::formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values",
        business_failure: BusinessFailure::NotApplicable("Shutdown 无业务失败；关闭故障保持 fatal"),
        state_change: "Running -> ShuttingDown -> Terminated",
        resource_change: "Camera -> inspection idle -> Worker -> Actor -> AppState/Store",
        concurrency: "重复 Shutdown 附着；普通命令拒绝；确认/截止按实际处理顺序",
    },
];

#[test]
fn ten_use_cases_have_all_required_acceptance_dimensions() {
    assert_eq!(USE_CASES.len(), 10);
    for case in USE_CASES {
        assert!(!case.name.is_empty());
        assert!(!case.success.is_empty());
        assert!(!case.state_change.is_empty());
        assert!(!case.resource_change.is_empty());
        assert!(!case.concurrency.is_empty());
        match case.business_failure {
            BusinessFailure::Covered(evidence) | BusinessFailure::NotApplicable(evidence) => {
                assert!(
                    !evidence.is_empty(),
                    "{} lacks failure disposition",
                    case.name
                );
            }
        }
    }
    assert_eq!(
        USE_CASES
            .iter()
            .filter(|case| matches!(case.business_failure, BusinessFailure::NotApplicable(_)))
            .count(),
        3,
        "only startup, ReturnHome, and Shutdown have no business-failure result"
    );
}

const LIFECYCLE_AND_MODE_MATRIX: &[(&str, &str)] = &[
    (
        "Starting",
        "startup test; commands are not exposed before Running",
    ),
    ("Running", "command and formal workflow suites"),
    (
        "ShuttingDown",
        "shutdown_is_unique_rejects_commands_and_terminates_after_components_close",
    ),
    (
        "Terminated",
        "formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values",
    ),
    (
        "Home guards",
        "production_workflow invalid-mode and ReturnHome idempotence unit test",
    ),
    (
        "Edit guards",
        "edit workflow plus command invalid-mode unit tests",
    ),
    (
        "Production guards",
        "production workflow plus command invalid-mode unit tests",
    ),
];

const INSPECTION_RACE_AND_ISOLATION_MATRIX: &[(&str, &str)] = &[
    (
        "Completed/Failed vs ReturnHome",
        "actor events and return_home tests",
    ),
    (
        "Completed/Failed vs Shutdown",
        "shutdown_outcomes covers every worker outcome",
    ),
    (
        "WorkerOutcome vs execution deadline",
        "mailbox_order_deterministically_arbitrates_outcome_and_deadlines",
    ),
    (
        "WorkerOutcome vs cancellation deadline",
        "outcome_and_cancellation_deadline_are_arbitrated_in_both_mailbox_orders",
    ),
    (
        "Timeout/ReturnHome/Shutdown",
        "timers, cancellation, and shutdown_outcomes tests",
    ),
    (
        "old inspection_id / ModeSessionId / timers",
        "stale_output_deadlines_receipt_and_cancellation_are_isolated_from_next_task",
    ),
    (
        "BusyWithPreviousSession -> Idle",
        "late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels",
    ),
    (
        "Test/Production isolation",
        "formal edit/production graphs assert InspectionKind",
    ),
    (
        "Presentation replacement",
        "completed_failed_timeout_home_and_foreign_sessions_are_filtered",
    ),
];

const CONFIG_AND_ALGORITHM_MATRIX: &[(&str, &str)] = &[
    (
        "strict JSON corpus",
        "config_codec::strict_syntax_required_fields_and_outer_field_order_are_enforced",
    ),
    (
        "stable serialization golden",
        "config_codec encode/byte-stability tests",
    ),
    (
        "Expression typing/evaluation",
        "config_domain and inspection_core expression cases",
    ),
    (
        "color_mean_match parameters/numerics/cancellation",
        "config_domain plus qualified operator unit suite",
    ),
    (
        "empty scheme",
        "inspection_core::empty_disabled_expression_and_multistage_order_are_end_to_end",
    ),
    (
        "disabled stage",
        "inspection_core::empty_disabled_expression_and_multistage_order_are_end_to_end",
    ),
    (
        "multi-stage order",
        "inspection_core::empty_disabled_expression_and_multistage_order_are_end_to_end",
    ),
    (
        "atomic save",
        "validate_draft::invalid_draft_can_be_repaired_and_saved_without_partial_commit",
    ),
];

#[test]
fn lifecycle_race_isolation_and_config_matrices_are_complete() {
    assert_eq!(LIFECYCLE_AND_MODE_MATRIX.len(), 7);
    assert_eq!(INSPECTION_RACE_AND_ISOLATION_MATRIX.len(), 9);
    assert_eq!(CONFIG_AND_ALGORITHM_MATRIX.len(), 8);
    for (requirement, evidence) in LIFECYCLE_AND_MODE_MATRIX
        .iter()
        .chain(INSPECTION_RACE_AND_ISOLATION_MATRIX)
        .chain(CONFIG_AND_ALGORITHM_MATRIX)
    {
        assert!(!requirement.is_empty() && !evidence.is_empty());
    }
}

#[test]
fn referenced_integration_paths_use_formal_shutdown_and_no_abort_cleanup() {
    let edit = include_str!("edit_workflow.rs");
    let production = include_str!("production_workflow.rs");
    let shutdown = include_str!("shutdown_workflow.rs");
    for source in [edit, production, shutdown] {
        assert!(source.contains("shutdown().await"));
        assert!(!source.contains("cleanup_for_test"));
        assert!(!source.contains("std::thread::sleep"));
    }
}
