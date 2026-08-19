# 阶段 4：Worker 与 Inspection Actor 验证记录

## 1. 验证范围与边界

本记录对应 `04-worker-and-actor.md` 的实施范围、测试要求、交付物和完成标准，并执行阶段 4 执行计划步骤 8。

本次验证仅使用固定测试 Frame、固定 Inspection Plan、专用 Worker、Actor 测试替身、`ManualTimeDriver` 和显式邮箱处理屏障。未运行 GUI，未访问真实摄像头，未引入 App Controller 或完整应用关机协调。Actor 的生产 `spawn` 边界为 crate 内部接口，因此完整 Actor/Worker 状态机验收位于 `src/inspection/actor.rs` 与 `src/inspection/worker.rs` 的 crate 内测试；`tests/inspection_actor.rs` 从公开协议边界补充资源生命周期集成检查。


## 2. 阶段集成验收矩阵

| 规约范围 | 自动化证据 | 实际结果 |
| --- | --- | --- |
| Accepted → Running；Running/Cancelling 时 Busy；Worker 接受后才响应 | `inspection::actor::tests::submit::accepted_commits_running_before_response_and_busy_has_no_worker_side_effect` | 通过 |
| Completed(Pass/Fail) 与可靠完成事件；Failed 与可靠失败事件；Idle 在事件前提交 | `inspection::actor::tests::outcomes::running_completed_and_failed_publish_presentation_after_idle`；`tests/inspection_core.rs` 的 `documented_example_strictly_decodes_builds_and_passes_deterministically`、`business_fail_is_completed_and_not_execution_failed`、`failed_and_cancelled_are_distinct_end_to_end_and_release_inputs` | 通过 |
| Worker 独立具名 OS 线程；Completed/Failed/Cancelled 各恰好一个 WorkerOutcome；无重试 | `inspection::worker::tests::maps_all_core_outcomes_once_without_retry_on_named_thread` | 通过 |
| Worker 单任务、输出收据、OutcomePending 时拒绝提交/关闭 | `inspection::worker::tests::pending_output_guards_submission_and_close_until_acknowledged` | 通过 |
| Timeout 首次取消、取消宽限期、计时器不提前 | `inspection::actor::tests::timers::execution_timer_never_fires_early_and_timeout_starts_cancellation`；`cancellation_deadline_is_measured_from_first_cancellation` | 通过 |
| ReturnHome 会话匹配、过期会话丢弃、首次原因固定 | `inspection::actor::tests::cancellation::return_home_matches_session_and_first_reason_remains_fixed` | 通过 |
| Shutdown：Idle 立即应答；Running 取消并等待；首次原因固定 | `inspection::actor::tests::cancellation::shutdown_is_immediate_when_idle_and_is_first_reason_when_running` | 通过 |
| Cancelling 丢弃 Completed/Failed 业务载荷；三种 WorkerOutcome 仅证明终止；仅 Timeout 发事件 | `inspection::actor::tests::outcomes::cancelling_discards_every_worker_payload_and_timeout_emits_only_timeout` | 通过 |
| Actor 在 Worker 执行期间保持邮箱可响应，同一邮箱串行裁决 | Busy、取消和确定性邮箱竞争测试共同覆盖；Worker 具名独立线程测试证明 Core 不占用 Actor 任务 | 通过 |
| WorkerOutcome/执行截止两种顺序；WorkerOutcome/取消截止两种顺序 | `inspection::actor::tests::outcomes::mailbox_order_deterministically_arbitrates_outcome_and_deadlines`；`outcome_and_cancellation_deadline_are_arbitrated_in_both_mailbox_orders` | 通过 |
| 完成事件后的迟到取消；旧任务输出、截止、收据和取消与新任务隔离 | `inspection::actor::tests::outcomes::late_cancellation_after_completed_or_failed_event_cannot_change_next_task`；`stale_output_deadlines_receipt_and_cancellation_are_isolated_from_next_task`；`cancelled_signal_from_previous_task_does_not_cancel_next_task` | 通过 |
| 状态投影仅作观察；申请响应、关机等待、WorkerOutcome、领域事件和关闭确认走可靠边界 | `accepted_commits_running_before_response_and_busy_has_no_worker_side_effect`；`shutdown_is_immediate_when_idle_and_is_first_reason_when_running`；outcome 测试；close 测试；`inspection::actor::state::projections_copy_only_committed_protocol_values` | 通过 |
| Busy、过期输出和 Cancelling 载荷释放；Presentation 独立持有 Frame；Timeout 事件不持有 Frame | `inspection::actor::tests::outcomes::presentations_own_resources_but_discarded_cancelling_payloads_release_them`；`stale_output_deadlines_receipt_and_cancellation_are_isolated_from_next_task`；`tests/inspection_actor.rs::projections_and_timeout_events_do_not_extend_frame_lifetime` | 通过 |
| Actor/Worker 关闭、重复关闭幂等、线程和通信资源释放；运行/取消中关闭守卫 | `inspection::worker::tests::close_waits_for_thread_exit_and_is_idempotent`；`inspection::actor::tests::close::idle_close_is_idempotent_and_releases_driver_and_channels`；`close_while_running_panics_instead_of_confirming`；`close_while_cancelling_panics_instead_of_confirming` | 通过 |

## 3. 对阶段交付物与完成标准的核对

- Inspection Worker、唯一输出映射、输出收据和关闭协议：由 Worker 三项测试及全目标构建验证。
- Inspection Actor 生命周期、任务状态机、消息/响应/投影/领域事件和计时器：由 Actor 状态表、计时器、竞争、资源及关闭测试验证。
- 固定检查可在无 GUI、无 App Controller、无真实摄像头条件下完成并取得可靠事件：由固定请求/计划的 Actor outcome 测试验证。
- Busy、Timeout、ReturnHome、Shutdown、首次取消固定及 Cancelling 输出丢弃：矩阵对应测试全部通过。
- 每个已接受 Worker 任务恰好一个 WorkerOutcome：Worker 三输出映射测试通过。
- 竞争只由 Actor 实际邮箱处理顺序决定：双向显式顺序测试通过，不依赖随机 sleep。

## 4. 验证命令与实际结果

| 命令 | 实际结果 |
| --- | --- |
| `env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check` | 通过；退出码 0，无输出 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings` | 通过；退出码 0，dev profile 完成 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features` | 通过；退出码 0。库测试 121 项、集成测试 20 项，共 141 项通过，0 失败、0 忽略；示例与 main 测试目标亦通过 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features` | 通过；退出码 0，dev profile 完成 |
| `git diff --check` | 通过；退出码 0，无输出 |

并行执行 Nix 命令时出现过等待 package cache/build directory 文件锁以及一条 Nix eval-cache SQLite busy 的 `error (ignored)` 提示；命令随后正常完成且退出码均为 0。这不是 Nix 不可执行情形，未使用等价 Cargo 命令替代。

## 5. 偏差、阻塞项、残余风险与未完成事项

### 偏差

- 步骤 8 所述端到端 Actor/Worker 验收主要使用 crate 内自动化测试，而不是扩大生产 API 以供外部集成测试调用；原因是生产 `spawn`、可控 Worker 注入和显式内部消息注入均按已批准边界保持 crate 内可见。公开集成测试只验证协议资源边界。
- 本步骤未新增测试：计划步骤 1 至 7 已建立覆盖矩阵所需的确定性测试，本步骤复核并执行了这些既有测试。

### 阻塞项

无。

### 残余风险

- 未进行 GUI、真实摄像头和完整应用关机协调验证；这些属于阶段 4 明确非目标，而非本次自动化验收失败。
- 线程调度本身不作时序断言；竞争裁决使用可控邮箱顺序、手动时钟和明确处理屏障验证。

### 未完成事项

无阶段 4 范围内未完成事项。
