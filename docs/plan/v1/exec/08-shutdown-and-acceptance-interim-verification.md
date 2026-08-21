# 阶段 8 步骤 1～5 临时验证记录

## 1. 记录范围与结论边界

本文依据当前工作树、提交历史、源码和本次实际命令结果，记录阶段 8 步骤 1～5 的临时状态。它不是阶段 8 最终验证记录，也不替代 `08-shutdown-and-acceptance-execution.md` 的完成条件。

当前结论仅为：步骤 1～4 已分别提交；步骤 5 有未提交实现和部分自动化证据，但其验证命令存在失败且计划覆盖尚不完整，因此**步骤 5 未达到完成条件**。步骤 6～7 未执行。不得据此声称阶段 8、v1 或发布候选已经通过。

## 2. 可核实事实来源

- `git log --oneline -12`：确认步骤 1～4 对应提交及顺序。
- `git show --stat` / `git show`：确认四个提交的实际文件范围，并确认步骤 3 的 GUI 变更仅为新增 `ShuttingDown` 响应分支以保持穷尽匹配和编译。
- `git status --short`、`git diff -- src/app_controller/actor.rs`、`git diff --numstat`：确认步骤 5 仅存在于当前未提交的 `src/app_controller/actor.rs` diff（563 行新增、8 行删除）；执行计划文件在检查开始前已是未跟踪文件。
- `src/app_controller/actor.rs` 当前源码及其中测试名称。
- 本文第 5 节列出的本次实际运行命令和输出结果。

预存的 `docs/plan/v1/exec/08-shutdown-and-acceptance-execution.md` 未因本次记录而修改；本文也未修改核心规约、源码或既有验证记录。

## 3. 步骤 1～4 的提交状态

| 步骤 | 提交 | 当前可核实的提交摘要 |
| --- | --- | --- |
| 1 | `8d71639` | `test: qualify shutdown configuration`；提交修改 `src/lifecycle.rs`、`tests/support/mod.rs`、`tests/support_tools.rs`。 |
| 2 | `7f26fd8` | `feat: add component shutdown resource boundaries`；提交修改 `src/camera/actor.rs`、`src/frame_store.rs`。 |
| 3 | `5d8b14f` | `feat: define application shutdown protocol`；提交修改 App Controller 消息/快照以及 `src/gui.rs`、`src/gui/edit.rs`。 |
| 4 | `a02dba5` | `refactor: centralize shutdown ownership`；提交修改 `src/app_controller/actor.rs`、`src/lifecycle.rs`。 |

步骤 3 的 `src/gui.rs` 和 `src/gui/edit.rs` 变更是经用户授权的最小 GUI 编译适配：只为新增的 `ShuttingDown` 响应补充匹配分支及显示/失败文本；该提交没有实现 GUI 关机交互，也不构成 GUI 手工验收证据。

## 4. 步骤 5 当前未提交实现

当前 `src/app_controller/actor.rs` diff 可核实包含：

- `AppControllerClient::shutdown()`，通过既有有界 FIFO 命令邮箱发送 `Shutdown` 并等待独立 oneshot 响应。
- Driver 收到首次 `Shutdown` 后取走唯一关机依赖并进入 `run_shutdown`；Shutdown 不进入前台操作序列。
- 发布 `ShuttingDown`、无 `AppState`、`CommandStatus::Idle` 的快照。
- 按 Camera stop → Inspection shutdown cancel/Idle → Worker close → Inspection Actor close → Store clear/Camera driver finish → `Terminated` 的代码顺序等待可靠边界。
- Camera、Worker、Inspection Actor 三个带固定截止的等待边界；截止先被处理时 panic。
- 关机等待期间继续处理邮箱：重复 Shutdown 附着等待者，八类普通命令返回各自的 `ShuttingDown`；InspectionEvent 被接收并丢弃。
- 成功路径完成全部等待者；fatal 路径没有发送成功值的显式补偿逻辑。
- 新增关机来源、重复请求/命令拒绝、迟到事件释放及三个截止竞争边界的单元测试。

以上是代码和测试当前表达的行为，不等同于计划全部要求已经验证。

## 5. 本次实际自动验证

### 5.1 通过

- `cargo fmt --check`：通过。
- `cargo test --lib app_controller::actor::tests::commands`：2 个测试通过：
  - `executing_idle_response_order_and_increasing_sequences`
  - `unfinished_command_prevents_fifo_successor_from_starting`
- `cargo test --lib app_controller::snapshot`：8 个测试通过：
  - `home_preserves_previous_cancelling_activity`
  - `non_running_lifecycles_force_unavailable_idle_snapshot_fields`
  - `running_without_app_state_is_rejected`
  - `non_running_with_app_state_is_rejected`
  - `snapshot_clone_survives_after_app_state_is_dropped`
  - `inspection_status_obeys_the_complete_four_rule_matrix`
  - `running_composes_all_three_app_states`
  - `starting_camera_and_production_owned_display_fields_are_composed`
- `cargo test --lib inspection::actor::tests::cancellation`：2 个测试通过：
  - `return_home_matches_session_and_first_reason_remains_fixed`
  - `shutdown_is_immediate_when_idle_and_is_first_reason_when_running`
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。

### 5.2 关机测试的已有自动证据与失败

`cargo test --lib app_controller::actor::tests::shutdown` 实际运行 11 个测试，其中 10 个通过、1 个失败。通过的测试为：

- `shutdown_is_unique_rejects_commands_and_terminates_after_components_close`
- `shutdown_can_start_from_home`
- `shutdown_can_start_from_edit_mode`
- `shutdown_wait_boundary_discards_late_inspection_events`
- `camera_confirmation_precedes_deadline_deterministically`
- `camera_deadline_precedes_confirmation_panics_without_completion`
- `worker_confirmation_precedes_deadline_deterministically`
- `worker_deadline_precedes_confirmation_panics_without_completion`
- `actor_confirmation_precedes_deadline_deterministically`
- `actor_deadline_precedes_confirmation_panics_without_completion`

失败测试为 `shutdown_can_start_from_production_mode`。实际输出显示 Fake Camera 脚本耗尽（`ScriptExhausted`），随后 Camera Actor、Stop 响应及 App Controller Shutdown 响应链路发生 panic/通道关闭。该命令在本次串行验证和随后单独重跑中均得到相同的 10 通过、1 失败结果。因此，不能把步骤 5 的关机测试验证命令记录为通过。

## 6. 尚缺证据与完成条件判断

当前自动证据覆盖了 Home/Edit 发起、单个 Production 用例的代码存在但运行失败、重复 Shutdown、八类普通命令拒绝、迟到 InspectionEvent 载荷释放，以及 Camera/Worker/Actor 的确认先到和截止先到辅助边界。

仍缺少或尚未形成通过证据的项目至少包括：

- Production 模式发起关机的稳定通过证据。
- Running/Cancelling 检查的完整矩阵，以及 WorkerOutcome 为 Completed、Failed、Cancelled 和首次原因为 Timeout、ReturnHome、Shutdown 的步骤 5 端到端证据。
- Scheme Manager 操作在途时 Shutdown 严格保持 FIFO 排队的专门关机测试。
- 各阶段关闭错误、响应通道关闭、driver panic、错误顺序以及 fatal 路径不完成所有等待者的完整证据。
- AppState、模式配置/草稿/Plan/Presentation、Store Frame、关闭 future、通信边界和核心句柄在规定边界释放的系统性 Drop/Weak/join 证据。
- 步骤 6 计划的正式 `tests/shutdown_workflow.rs` 故障注入与资源释放矩阵，以及后续步骤 8～11 的 v1 验收、不变量证据、手工验收和最终验证记录。

故步骤 5 当前**未达到**“关机顺序严格且只启动一次、拒绝/重复请求边界完整、仅完整释放后完成、fatal 不伪装为优雅完成”的整体完成条件。

## 7. 未执行范围、阻塞与残余风险

- 步骤 6～7 未执行。
- 未启动或测试 GUI；未测试真实窗口关闭、按钮禁用或退出行为。
- 未访问或测试真实摄像头。
- 未在目标环境/目标硬件上测试，也未执行长时间、最大 Frame、内存趋势、取消延迟或反复关机手工验收。
- 当前直接阻塞是 `shutdown_can_start_from_production_mode` 的 Fake Camera 脚本耗尽失败；在不修复并重验前，步骤 5 自动门禁不能通过。
- 当前步骤 5 diff 尚未提交，仍可能变化；它也尚未经过步骤 6 的故障注入和资源释放验证。
- 执行计划当前为预存的未跟踪文件；本记录不改变其内容或追踪状态。

因此，本记录不得用于宣称阶段 8、v1 或发布候选通过。
