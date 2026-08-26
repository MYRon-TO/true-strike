# 阶段 3 执行日志：颜色鲁棒性与 HSV 提取

## 基线

- 执行计划：`docs/plan/v2/exec/03-color-robustness-extraction.md`。
- 阶段 3 起点提交：`2706e6344ead738dbbd5755eed6f657631c7d5b3`。
- 分支：`v2`。
- 开始时工作区无未提交改动。
- 阶段 2 执行日志标记步骤 1～9 已完成，GUI 手工门禁用户回复 A，最终项目级验收通过。
- 基线验证：`cargo test --all-targets --all-features`、`cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings` 全部通过；库单元测试 290 项通过，全部集成测试和 examples 通过。

## 步骤状态和提交号

| 步骤 | 状态 | 提交号 | 验证汇总 |
| --- | --- | --- | --- |
| 1 | 已完成 | `9b65498` | `git diff --check` 通过；五份核心规约人工交叉检查一致。 |
| 2 | 已完成 | `0e9f8bd` | 共享测量 4 项、颜色算子 11 项测试通过；格式、Clippy、diff 检查通过。 |
| 3 | 已完成 | `dcb6c69` | 颜色算子 15 项、GUI 表单 7 项测试通过；格式、Clippy、diff 检查通过。 |
| 4 | 已完成 | `3832b88` | 消息 3 项、Actor 30 项、快照 11 项测试通过；格式、Clippy、diff 检查通过。Running 提取分支暂按计划使用明确 panic，步骤 5 必须移除；为穷尽匹配最小增加前台操作文本。 |
| 5 | 已完成 | `4f92849` | 首轮测试覆盖不足，经唯一一次返工补齐；Actor 38 项、edit_workflow 2 项测试通过，格式、Clippy、diff 检查通过。步骤 4 临时 panic 已移除。 |
| 6 | 已完成 | `93dc652` | 首轮发现迟到响应未解除命令锁，经唯一一次返工修复；颜色状态 6 项、表单 7 项、迟到响应 2 项测试及 update/refresh、格式、Clippy、diff 检查通过。 |
| 7 | 已完成 | `19daacc` | GUI 81 项测试通过；格式、Clippy、diff 检查通过。候选预览复用固定 Frame 的既有展示转换，未执行颜色测量。 |
| 8 | 已完成 | `f962cdc` | 新增 color_extraction_workflow 2 项；全量 323 项库测试及全部集成/示例目标通过；格式、Clippy、diff 检查通过；用户回复 A，确认 12 项 GUI 手工测试全部通过。 |
| 9 | 已完成 | `9cf9e99`（审查修复）＋本收尾提交 | 第一轮最终 Reviewer 发现的生产 GUI P1 已按用户选择 B 完成例外修复；第二轮最终 Reviewer 确认修复完整、无新增 P0/P1，允许带用户已接受风险收尾。两项用户选择 C 接受并延期的测试时序波动仍保留，最终全量门禁不记作稳定通过。 |

## GUI 手工测试门禁

- 步骤 8 自动化验证通过后，用户回复 A，确认 12 项 GUI 手工测试全部通过。
- 自动化全量验证首次出现既有 camera `ScriptExhausted` 时序失败；单独重跑 `shutdown_workflow` 及随后全量重跑均通过。

## 步骤 9 Worker 核对

- 提交证据：步骤 1～8 分别为 `9b65498`、`0e9f8bd`、`dcb6c69`、`3832b88`、`4f92849`、`93dc652`、`19daacc`、`f962cdc`；当时 `HEAD=f962cdc`，阶段起点 `2706e634..f962cdc` 区间恰含这 8 个步骤提交。
- Worker 验证曾通过 `cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings` 和一次 `cargo test --all-targets --all-features`；监督者随后执行的最终验证中，fmt 与 Clippy 通过，但全量测试未稳定通过，以下结果取代“最终全量门禁通过”的结论。
- 单一实现：生产代码仅 `src/scheme/operators/color_measurement.rs` 实现 ROI 栅格化、RGB 累加和 RGB→HSV；正式算子与提取协调分别调用该共享测量逻辑。
- 线程与 GUI 边界：GUI 无 `measure_roi_color` 调用；App Controller driver 只固定权威输入、启动阻塞测量并处理结果，不遍历像素或实现 RGB→HSV。
- 候选边界：`ColorTargetCandidate` 仅存在于提取消息、App Controller 在途协调和 GUI 本地状态；未进入 AppViewSnapshot、InspectionPresentation、配置编解码或检查结果。
- 参数与 mutation：颜色参数 schema 未增加 `ignore_h`；GUI 确认从当前权威参数构造一次 `ReplaceStageParameters`，只替换 target，保留 ROI 与 tolerance；提取候选不携带 tolerance。
- 范围核对：未发现阶段 4 以后能力、自动容差、多帧统计、颜色标定、轮廓提取或长期 Authoring Actor。
- GUI 用户门禁：步骤 8 用户明确回复 A，12 项全部通过。
- 监督者第一次全量测试失败：既有 shutdown 测试 `shutdown_stays_fifo_queued_behind_in_flight_scheme_manager_command` 出现无 formal shutdown ownership 的时序失败；该测试单独重跑通过。
- 监督者第二次全量测试失败：本阶段新增测试 `waiting_keeps_executing_processes_events_pins_frame_and_preserves_fifo` 对独立发送任务的邮箱顺序作了非确定性假设；实际 ReturnHome 先于 ModifyDraft，ModifyDraft 得到 `InvalidMode(Home)`。
- 用户选择 C：接受本阶段新增测试的已知时序波动，并明确推迟到下个阶段处理。因此最终全量门禁记录为“存在用户接受的已知波动”，不得记作稳定通过。
- 第一轮最终 Reviewer finding（生产 GUI P1）：`ConfirmColorTarget` 在其他命令在途时会先进入 `Applying`，随后对应 mutation 被 `SubmitMutation` 守卫丢弃，导致候选无法按预期应用。
- 用户选择 B，授权在原定只读收尾阶段例外修复该 P1。
- 修复提交：`9cf9e99`（`fix: guard color candidate confirmation`），属于最终审查修复，不冒充步骤 6 原提交。确认入口现在会在状态转移前检查 `command_in_flight`/`modify_observation`；阻塞时保留 `Candidate` 并提示，视图同时禁用应用按钮；新增 command 在途与 modify 在途两类回归测试。
- 修复验证：监督者执行 `cargo test gui::update`（4 项通过）、`cargo test gui::color_extraction_view`（4 项通过）、`cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings` 和 `git diff --check`，均通过。
- 第二轮最终 Reviewer 结论：`9cf9e99` 修复完整，无新增 P0/P1，允许带用户选择 C 已接受并延期的两项时序风险收尾。

## 遗留问题修复

- `shutdown_stays_fifo_queued_behind_in_flight_scheme_manager_command` 已修复：测试按确定顺序直接向同一 App Controller mailbox 提交 `EnterProductionMode` 和 `Shutdown`，并用各自的 oneshot 响应确认 Shutdown 在加载完成前保持排队，不再依赖两个独立发送任务的调度顺序。
- `waiting_keeps_executing_processes_events_pins_frame_and_preserves_fifo` 已修复：测试按确定顺序直接提交 `ModifyDraft` 和 `ReturnHome`，分别确认响应仍为空后再释放提取 gate，消除跨任务发送顺序假设。
- 两项测试各连续运行 30 次均通过；`cargo test --all-targets --all-features`、`cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings` 和 `git diff --check` 全部通过。上述两项时序风险已关闭。
