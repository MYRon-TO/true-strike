# 阶段 8 步骤 1～5 临时验证记录

## 1. 记录范围与结论边界

本文依据当前提交历史、源码和实际命令结果，记录阶段 8 步骤 1～5 的临时状态。它不是阶段 8 最终验证记录，也不替代 `08-shutdown-and-acceptance-execution.md` 的完成条件。

当前结论：步骤 1～5 已分别完成并提交，步骤 5 的计划验证和补充回归均已通过。步骤 6 及后续步骤尚未执行，因此不得据此声称阶段 8、v1 或发布候选已经通过。

状态更新：步骤 6～11 已于后续完成，最终验收已通过，见 `08-shutdown-and-acceptance-verification.md` 与 `08-system-invariants-evidence.md`。本文保留为步骤 1～5 的历史临时记录，不再作为当前状态依据。

## 2. 可核实事实来源

- `git log --oneline -10`：确认步骤 1～5 的提交及顺序。
- `git show --stat` / `git show`：确认各步骤的实际变更范围。
- `git status --short`：确认验证前工作树状态。
- App Controller、Camera、Inspection Actor、Worker 和 Latest Frame Store 当前源码。
- 本文第 5 节列出的实际自动验证结果。

`docs/plan/v1/exec/08-shutdown-and-acceptance-execution.md` 和核心规约未因本记录而修改。

## 3. 步骤 1～5 提交状态

| 步骤 | 提交 | 当前可核实的提交摘要 |
| --- | --- | --- |
| 1 | `8d71639` | `test: qualify shutdown configuration`；收口固定配置资格和关机测试基础设施。 |
| 2 | `7f26fd8` | `feat: add component shutdown resource boundaries`；建立 Store 清理和组件正常收尾边界。 |
| 3 | `5d8b14f` | `feat: define application shutdown protocol`；定义 Shutdown 命令、生命周期拒绝值和关机快照。 |
| 4 | `a02dba5` | `refactor: centralize shutdown ownership`；将正式关机能力和资源所有权组合进 App Controller。 |
| 5 | `e4aba41` | `feat: coordinate graceful application shutdown`；实现唯一 Shutdown 流程、命令拒绝和严格阶段协调。 |

步骤 3 对 `src/gui.rs` 和 `src/gui/edit.rs` 的修改仅用于处理新增的 `ShuttingDown` 响应并保持穷尽匹配和编译，不构成 GUI 关机交互或手工验收证据。

## 4. 步骤 5 实现状态

步骤 5 当前实现包括：

- `AppControllerClient::shutdown()` 通过既有有界 FIFO 命令邮箱发送 `Shutdown`，并等待独立 oneshot 响应。
- 首次 Shutdown 在 App Controller 串行命令顺序中提交 `ShuttingDown`；Shutdown 不进入 `ForegroundOperation`，不分配 `command_seq`。
- ShuttingDown 快照不持有 `AppState`，`screen` 和 `inspection_status` 为 `Unavailable`，`command_status` 为 `Idle`。
- 关机严格按 Camera stop → Inspection shutdown cancel/Idle → Worker close → Inspection Actor close → AppState/Store/通信资源释放 → `Terminated` 推进。
- Camera、Worker 和 Inspection Actor 分别使用应用级固定截止；确认和截止由协调方实际处理顺序裁决。
- 关机等待期间继续处理命令邮箱：重复 Shutdown 附着同一流程，八类普通命令立即返回各自的 `ShuttingDown`。
- ShuttingDown 期间继续消费并丢弃 InspectionEvent；Completed、Failed 和 TimedOut 均不得恢复模式或更新 Presentation。
- Camera 和 Inspection 投影变化继续发布为 ShuttingDown 快照，但投影不作为停止、Idle 或关闭完成条件。
- 仅在组件关闭、模式资源释放、Store 清空和通信边界收尾后提交 `Terminated` 并完成全部 Shutdown 等待者。
- fatal 路径不发送 `ShutdownCompleted`，不得伪装成 `Terminated`。
- 关机协调已从 App Controller 主 Driver 拆分至 `src/app_controller/actor/shutdown.rs`，主 Driver、关机协调和测试文件保持受控规模。

## 5. 实际自动验证

本次在当前源码上实际执行：

- `cargo fmt --check`：通过。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过。
- `cargo test --lib -- --test-threads=1`：222 个测试全部通过。
- `git diff --check`：通过。

步骤 5 重点证据包括：

- Home、EditMode、ProductionMode 均可通过正式生命周期路径完成关机。
- 三种模式关机测试连续重复 20 轮，每轮三项均通过，未再出现 Fake Camera `ScriptExhausted`。
- 首次 Shutdown 唯一启动流程；重复 Shutdown 共享完成边界；八类普通命令在 ShuttingDown 中可靠拒绝。
- Scheme Manager 操作在途时，Shutdown 保持 FIFO 排队；原命令完成前不提交 ShuttingDown。
- Camera、Worker、Inspection Actor 的确认先到与截止先到均有确定性测试；截止先到时 App Controller panic 且 Shutdown waiter 不成功。
- ShuttingDown 等待边界会丢弃 Completed、Failed 和 TimedOut，且这些事件不能推进关机阶段。
- Running 中 Completed 和 Failed 正常终止；Running 中 Cancelled 为 fatal，且不发布领域事件。
- Cancelling 中 Completed、Failed、Cancelled 三种 WorkerOutcome 均已覆盖。
- Timeout、ReturnHome、Shutdown 三种首次取消原因均已覆盖；后续 Shutdown 附着时保持首次原因。
- Timeout 只在任务终止并提交 Idle 后产生 TimedOut；ReturnHome 和 Shutdown 不产生模式领域事件。

## 6. 步骤 5 完成条件判断

步骤 5 当前满足：

- 关机顺序严格且唯一流程只启动一次；
- ShuttingDown 后普通命令立即可靠拒绝；
- 重复 Shutdown 附着同一完成边界；
- Shutdown 不越过尚未完成的 Scheme Manager 命令；
- Camera、Worker、Actor 的确认与截止竞争按协调方处理顺序裁决；
- InspectionEvent 在 ShuttingDown 中被过滤；
- 只有核心组件和应用资源完成规定收尾后才提交 Terminated 和 ShutdownCompleted；
- fatal 不伪装为业务错误、Terminated 或 ShutdownCompleted；
- Home、EditMode、ProductionMode 和检查取消矩阵具有自动化证据。

因此，步骤 5 已达到执行计划规定的完成条件。

## 7. 未执行范围与后续工作

- 步骤 6 的正式 `tests/shutdown_workflow.rs` 故障注入、可靠通道关闭、driver panic、错误顺序和系统性资源 Drop/Weak/join 证据尚未实施。
- 步骤 7 的 GUI 关机请求、窗口关闭拦截、业务控件禁用和完成后退出尚未实施。
- 步骤 8～9 的十个用例统一验收、竞争矩阵、系统级不变量证据清单和致命错误审计尚未实施。
- 未启动或测试 GUI，未执行真实窗口关闭测试。
- 未访问真实摄像头，未执行目标硬件、长时间运行、最大 Frame、内存趋势、取消延迟或反复关机手工验收。
- 步骤 10～11 的用户手工验收、项目级门禁和最终验证记录尚未执行。

因此，本记录只能证明步骤 1～5 的当前完成状态，不得用于宣称阶段 8、v1 或发布候选通过。
