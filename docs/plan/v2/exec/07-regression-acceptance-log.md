# 阶段 7 执行日志：回归、性能与 v2 验收

## 基线

- 分支：`pkg`
- HEAD：`a970bb5a9a0ff2e05f9f2c77c706bc04a9a0f651`
- 开始时 `git status --short --branch`：分支为 `pkg`，仅有执行开始前已存在的未跟踪计划文件 `docs/plan/v2/exec/07-regression-acceptance.md`。
- 阶段 1～6：逐份只读核对 `docs/plan/v2/exec/01-*-log.md` 至 `06-*-log.md`，各日志均将其阶段步骤或 WU 标记完成；阶段 6 的 WU0～WU12 完成，最终 Reviewer 无阻塞发现，GUI 功能逻辑手工门禁通过。

## WU 状态

| WU | 状态 | 提交 | 说明 |
| --- | --- | --- | --- |
| WU0 | 完成 | `653af99` | DF-1 修复后格式、Clippy、全量测试、报告只读检查、Nix 构建和 diff 检查全部通过；基础门禁解除。 |
| WU1 | 完成 | `eed5fb8` | P0-1～P1-5、阶段 7 自动化矩阵及 P2 无隐式依赖审计已登记；12 个真实缺口唯一分配至 WU2～WU5。 |
| WU2 | 完成 | `2deca78` | G2-1～G2-4 已由确定性测试及具名既有证据关闭；仅测试与发布记录变化，未修改生产代码。 |
| WU3 | 完成 | `fc4de10` | G3-1～G3-3 已由字段级颜色候选断言、committed synthetic 14/14 生产路径回归、最大工作量与 11 类确定性取消证据关闭；仅测试与记录变化。 |
| WU4 | 完成，Reviewer 检查点 A 通过 | `7dd1913` | G4-1～G4-2 已关闭；Reviewer 无 blocker/major，监督者复验通过。 |
| WU5-A（仅 G5-1） | 完成 | `d0712da` | 真实生产 shape 提取闭环证明先提取后单次 Insert、重提取单次 Replace、失败/取消零 mutation、冲突不重试和最终字段级草稿；G5-2、G5-3 及 WU5-D 未开始。 |
| WU5-B（仅 G5-2） | 完成 | `ffc0309` | 混合颜色+轮廓生产检查跨层测试固定接受时 Frame/Plan/身份，并验证有序输出与四类轮廓图元；G5-3、WU5-D 未开始。 |
| WU5-C（仅 G5-3） | 完成 | `a9cf6d9` | 具名应用级闭环证明未保存草稿 Test Plan、放弃后磁盘 Production Plan、会话身份隔离及保存重载；WU5-D、WU6 未开始。 |
| WU5-D / WU5 自动化 | 完成 | `f42fad6` | GUI 纯状态/视图辅助回归及 WU5-A/B/C 集成组合全部通过；不作为手工 GUI 证据；Reviewer 检查点 B 前不进入 WU6。 |
| WU6-A（最终质量门禁与发布证据） | 完成 | `2b4c2d4` | 候选 `efa95c43deef482f6dbca70a0a470f68a34be983` 的最终门禁全部通过并形成可复现证据。 |
| WU6-B（证据一致性与阶段清单收口） | 完成 | `07262b1` | 四份阶段文档已统一自动化、工控机与资格边界；P0/P1 逐项映射及 G2-1～G5-3 均关闭。 |
| 最终 Reviewer | 通过 | — | PASS，无 blocker/major；阶段 7 可最终接受，v2 P0/P1 可发布。 |

## 工控机确认

用户确认：提交 `a970bb5` 已在工控机上运行阶段 7 所需测试，运行状态良好、未发现异常。该确认覆盖阶段 7 的参考工控机端到端、单次性能、取消、GUI 手工检查和 30 分钟连续运行验收。设备当前不在用户身边，原始测试数据未导出，因此没有可记录的环境参数、逐项测量值、资源曲线或操作流水。

此确认与阶段 4 的参考设备资格豁免是两项独立证据；不得将本确认改写为阶段 4 资格样本曾在工控机执行。

## WU0 修复后质量门禁

| 命令 | 结果 | 证据 |
| --- | --- | --- |
| `git status --short --branch` | 通过 | `## pkg`；仅执行前已有的未跟踪阶段 7 执行计划。 |
| `cargo fmt --check` | 通过 | 无输出。 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 | DF-1 修复三项基线问题后无告警。 |
| `cargo test --all-targets --all-features` | 通过 | 20 个测试二进制/目标汇总 515 passed、0 failed（其中若干 example 目标为 0 tests）。 |
| `cargo run --release --example shape_qualification -- --check-reports` | 通过 | `shape qualification reports valid`；`qualification_images_read=false qualification_executed=false`。 |
| `nix build .#true-strike` | 通过 | 成功构建 `true-strike-0.1.0` derivation；产生的 `result` 符号链接已移除。 |
| `git diff --check` | 通过 | 无输出。 |

## 轮廓资格边界

- 已提交资格报告保留首次 2/4 失败，以及确认采集平移错误后唯一一次用户授权重试 4/4 通过的历史。
- 阶段 4 参考工控机门禁采用明确用户豁免，不是参考设备测量证据。
- `--group qualification` 的执行额度已消耗，入口永久关闭；WU0 未运行该命令。
- DF-1 修正只读检查的报告路径后，`--check-reports` 已通过；输出确认 `qualification_images_read=false qualification_executed=false`。

## WU1：规约、范围与现有覆盖审计

- 状态：完成，已通过监督者验收；提交 `eed5fb8`。仅修改发布证据与本执行日志，未修改正式规约、生产代码、测试或资格材料。
- P0/P1：已为 P0-1～P1-5 逐项登记正式规约章节、实现文件/符号、具名测试/报告/用户确认及状态；未以 WU0 全量测试汇总替代逐项证据。
- 一致性：静态核对稳定字段、错误码、单位、GUI 文本、固定 Frame、StageId、ModeSessionId、draft_version、候选所有权、Visualization 坐标、Plan 身份，以及颜色/轮廓描述符；未发现需要监督者行为裁决的规约冲突。
- 缺口：发布证据 §2.6 定义唯一清单：WU2 为 G2-1～G2-4，WU3 为 G3-1～G3-3，WU4 为 G4-1～G4-2，WU5 为 G5-1～G5-3。每项均记录预期行为、现有不足和建议测试位置。
- P2：P2-1 单实例、P2-2 摄像头部署配置、P2-3 持久预览纹理均未实施，分别仍属阶段 8/9；现有 P0/P1 以 actor 生命周期、固定部署 Frame 接口和数据型 Presentation 为边界，未发现隐式依赖。
- 资格边界：只读引用既有报告；WU1 未运行测试、`--check-reports` 或 qualification，未读取未跟踪真实图像。

## WU2：配置、草稿与表达式回归

- 状态：完成；提交 `2deca78`。G2-1～G2-4 已关闭，不表示 WU3～WU6 或 v2 发布验收完成。
- G2-1：复用 `scheme::mutation::tests::set_stage_display_name_validates_after_lookup_and_only_changes_the_name`，直接串联重复 display_name、改名后 StageId/DecisionRule/参数引用稳定及非法名称原子拒绝。
- G2-2：新增 `six_stage_mutations_each_produce_exactly_one_atomic_candidate`，以完整期望候选表覆盖插入、删除、移动、启停、替参和改名；失败职责测试更名为 `six_stage_mutation_failures_leave_the_complete_input_unchanged` 并逐案比较完整输入。
- G2-3：复用 `enter_edit::stage_display_name_modify_is_atomic_and_versioned_for_both_observation_orders` 的版本冲突、两种观察顺序与最高版本收敛；新增 `validate_draft::save_io_failure_preserves_revision_version_and_complete_draft_snapshot`，确定性制造原子替换 I/O 失败并断言 revision、draft_version、完整草稿和目标不被替换；未保存确认复用 `gui::leave::tests` 的取消、放弃和保存失败三种真实组合。
- G2-4：新增 `formal_color_and_shape_fields_are_complete_and_exactly_type_filtered`，断言同一草稿颜色+轮廓 11 项 DecisionField 全集、稳定顺序及 Bool/Float64 精确过滤；复用 `statuses_preserve_original_ids_and_never_auto_select` 与 `registered_operator_replacement_reports_field_missing_and_preserves_ids` 证明禁用、删除、替换后旧 ID 保留为 invalid 且不自动选择。
- 过滤器修正：原计划中的 `gui::expression_tests`、`gui::reference_candidates_tests`、`app_controller::actor_tests` 各执行 0 项；监督者确认是模块路径错误并将权威计划修正为 `gui::expression::tests`、`gui::reference_candidates::tests`、`app_controller::actor::tests`。正确过滤器分别通过 10、14、48 项。
- 验证：`config_codec` 10、`config_domain` 5、`edit_workflow_stage2` 1、`scheme` 118、`gui::expression::tests` 10、`gui::reference_candidates::tests` 14、`gui::update_tests` 18、`app_controller::actor::tests` 48、`gui::leave::tests` 3，均 0 failed；格式、Clippy、diff 检查通过。
- 边界：未运行 qualification；未修改生产代码、公共类型、正式规约、资格材料或 GUI 行为。

## WU3：颜色、轮廓与资格证据回归

- 状态：完成；提交 `fc4de10`。只关闭 G3-1～G3-3，不表示 WU4～WU6 或 v2 发布验收完成。
- G3-1：复用 `gui::color_extraction::tests::confirm_builds_one_replace_and_preserves_every_non_target_value` 证明已有阶段确认只替换 target 并保留 roi+tolerance；增强 `gui::update_tests::forms::new_color_candidate_is_applied_only_to_the_insert_form`，以非推荐用户 tolerance 和独立 ROI 字段快照证明新建阶段提取不自动改写，确认仅替换 target。
- G3-2：`--group synthetic` 使用 committed manifest 和当前提取/匹配实现逐样本 14/14 通过；有限正负平移/旋转匹配，超限平移、超限旋转、局部破损、额外干扰及相似错误图案均不匹配。未读取 qualification 图像，未运行 qualification。
- G3-3：具名测试验证最大 fixture 使用 1280×720、8192 点、±16 px、±8°；`--max-workload` 开发机 release 为 265.170 ms，保守峰值 18,624,512 bytes。`--cancellation` 对 ROI 行、横/纵平滑、Sobel/NMS、滞后队列、模板输出前、距离正/反向、搜索批次、最终反向候选、输出构造前共 11 类确定性注入均 `partial_result=false`，最大 0.253 ms。
- 验证：`cargo test color` 52 passed；`cargo test shape` 相关目标 127 passed；`cargo test --test inspection_core` 12 passed；synthetic 14/14、tuning 4/4；最大工作量、11/11 取消、报告只读检查、格式、Clippy、diff 检查全部通过。
- 证据边界：tuning 使用本机已存在 ignored 冻结资产；性能/取消数值是开发机结果，不是工控机数据。`--check-reports` 明确 `qualification_images_read=false qualification_executed=false`；首次 2/4 与授权重试 4/4 历史未变。

## WU4：Actor、并发、取消、关机与资源回归

- 状态：完成；提交 `7dd1913`。Reviewer 检查点 A 已通过，只关闭 G4-1～G4-2，不表示 G5、WU6 或 v2 发布验收完成。
- G4-1：新增 `inspection::actor::tests::timers::timeout_busy_and_session_cancellation_keep_original_identity_and_first_reason`，使用受控时钟组合证明运行中第二会话收到携带原 inspection_id 的 Busy，错误 ModeSessionId 取消无效，到时后 Timeout 首因不被错误或正确会话的后续取消覆盖；复用 `app_controller::actor::tests::return_home::late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` 证明 ReturnHome、旧事件过滤和新会话仍忙。
- G4-2：新增 `inspection::worker::tests::rejected_and_completed_tasks_release_frame_and_plan_resources_at_worker_boundaries`，以 Weak 引用证明 Worker 忙拒绝及完成输出边界释放任务 Frame/Plan；复用 shutdown workflow 的真实生命周期 Camera 停止/关闭确认、App Controller 三阶段关闭确认、晚到 InspectionEvent 通道载荷 Frame 释放、actor 丢弃 Presentation 资源，以及 shape 全取消点无部分结果，覆盖规约可观察资源而不暴露内部缓冲。
- 验证：App Controller actor 48、Inspection actor 22、Inspection worker 5、Camera actor 11、Frame Store 6、camera_actor 1、shutdown_workflow 2，均 0 failed；格式、Clippy、diff 检查通过。
- 边界：无 sleep；未修改生产代码、公共协议、正式规约、GUI 或资格材料；未运行 qualification。G5-1～G5-3 与 WU6 保持未关闭。

## Reviewer 检查点 A

- Reviewer 审查范围：`068d6d9..6144115`，覆盖 WU2～WU4 的测试、发布证据和执行日志；结论 PASS，无 blocker、无 major，可进入 WU5。
- Reviewer 确认 G2-1～G4-2 由真实、确定性测试关闭，无 sleep、无生产代码/资格历史/P2 范围漂移，G5-1～G5-3 保持未关闭。
- 监督者复验：`git show`/累计 `src` diff 仅包含 6 个测试文件，`cargo test scheme` 118 项通过，`cargo test inspection::actor::tests` 实际 22 项通过；Reviewer 关于 23 项的 minor 计数结论不成立，日志原 22 项准确。
- 监督者重新执行 synthetic 14/14、tuning 4/4、最大工作量、11/11 取消和 `--check-reports` 均通过；本次最大工作量 266.388 ms、最大取消延迟 0.180 ms，均为开发机证据；`qualification_images_read=false qualification_executed=false`。
- Reviewer 的可选 minor“固定完整 11 个取消名称集合”不影响当前证明：现有测试逐检查点要求真实到达且返回 Cancelled、无部分结果，不追加重复测试。

## WU5-A：G5-1 真实轮廓编辑闭环

- 状态：完成，已通过监督者验收；提交 `d0712da`。只关闭 G5-1。G5-2、G5-3、WU5-D 均未开始。
- 跨层证据：增强 `tests/edit_workflow/real_shape_loop.rs::real_shape_extraction_commits_only_complete_insert_and_identity_preserving_reextract`，确定性合成 Frame 经真实生产提取 API；NoFrame 与候选待确认期间草稿保持 version 0/零阶段，成功后仅一次完整 InsertStage。
- 重提取：已有阶段以不同 ROI/low/high 真实提取新模板，仅一次 ReplaceStageParameters；最终快照、保存和重载逐字段保持 StageId、display_name、OperatorId、enabled 及六项 match 参数，只替换 search ROI、low/high 和 template。
- 冲突与取消：Insert/Replace 各自以 stale version 得到 DraftVersionConflict 后完整草稿不变，测试显式仅以正确版本提交一次、无自动重试；复用 `gui::update_tests::shape_confirm::new_shape_confirmation_seam_builds_one_complete_insert_and_cancel_sends_zero` 证明取消零 mutation，并复用 existing confirmation 测试证明 GUI 只构造一个 Replace。
- 验证：`edit_workflow` 4、`gui::update_tests` 18、App Controller shape extraction 8、shape template match 24 项通过；格式、Clippy、diff 检查通过。未运行 qualification，无 sleep，无生产或 GUI 行为变化，无需用户手工复测。

## WU5-B：G5-2 混合 Plan 固定输入与 Presentation

- 状态：完成，已通过监督者验收；提交 `ffc0309`。只关闭 G5-2。G5-3、WU5-D 均未开始。
- 跨层证据：新增 `tests/production_workflow.rs::accepted_mixed_plan_pins_frame_identity_outputs_and_shape_primitives`，由确定性 1280×720 合成 Frame 构建真实颜色+轮廓 Plan，经 App Controller、Inspection Actor/Worker 和生产算子完成检查；不使用 sleep 或真实未跟踪图像。
- 固定输入：接受后改写配置来源中的阶段显示名与顺序，并等待 Latest Frame 前进；Presentation 仍自持有 metadata.frame_id 对应 Frame，metadata 等于接受响应，stage identities 保持接受时 Plan 的 StageId、顺序和显示名。
- 输出与图元：stage_outputs 严格按 Plan 为 color、shape；color 不贡献图元，shape 恰好贡献 SearchRegion、ExpectedTemplate、BestMatch、MissingTemplate 四类，source_stage_id 均为 shape StageId，PixelRect/PixelPointSet 坐标均在固定 Frame 界内。Failed/Cancelled 不泄漏部分结果复用 `inspection_core::failed_and_cancelled_are_distinct_end_to_end_and_release_inputs` 与 `inspection::actor::tests::outcomes` 既有直接证据。
- 验证：`production_workflow` 2、`edit_workflow` 4、`inspection_core` 12、App Controller test inspection 2、Inspection actor outcomes 9 项通过；格式、Clippy、diff 检查通过。仅测试与记录变化，未运行 qualification，无 GUI/生产行为变化，无需用户手工复测。

## WU5-C：G5-3 应用跨模式生命周期闭环

- 状态：完成，已通过监督者验收；提交 `a9cf6d9`。只关闭 G5-3；WU5-D、WU6 未开始。
- 跨模式证据：新增 `tests/application_workflow.rs::home_edit_unsaved_test_production_disk_save_reload_isolated_lifecycle`，从初始 Home 进入 Edit，将未保存阶段名和 AlwaysPass mutation 立即用于 Test inspection，并断言接受 metadata、ModeSessionId、固定阶段身份和 Pass 结果。
- 磁盘与隔离：ReturnHome 放弃未保存草稿后进入 Production，断言新 ModeSessionId、磁盘原阶段名及 Fail 正常结果，直接排除 Production 复用已放弃草稿；随后再次 Edit 保存名称、Home、重载并观察 revision 2 和已保存名称。
- 组合证据：ReturnHome 期间旧完成/取消事件过滤及无隐式重试复用 `app_controller::actor::tests::return_home::late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels`；活动检查关闭可靠性复用 `shutdown_workflow::formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values` 与 `app_controller::actor::tests::shutdown` 具名测试，避免重复巨型闭环。
- 边界：FakeCamera 使用门闩，结果等待使用 watch；无 sleep、wall-clock 猜测或真实未跟踪图像。仅测试与记录变化，无生产/GUI 行为变化，不需用户手工复测；未运行 qualification。

## WU5-D：GUI 纯逻辑回归与 WU5 集成收口

- 状态：WU5-D 与 WU5 自动化完成，已通过监督者验收；提交 `f42fad6`。Reviewer 检查点 B 前不进入 WU6。仅复核既有测试并更新记录，未新增或修改测试、生产代码、正式规约或资格材料，未运行 qualification。
- GUI 纯逻辑：`gui::update_tests` 18 项覆盖 Edit 提取/修改命令锁定、颜色与轮廓候选 generation 失效、晚到候选丢弃、取消零 mutation 及 ROI 表单隔离；`gui::roi::tests` 2 项与 `gui::preview_geometry::tests` 5 项覆盖图元排序/样式、ROI/像素/letterbox 几何和固定 Frame 映射；`gui::tests` 18 项覆盖 Home/Edit/Production 本地按钮可用性、生产预览/ROI、结果身份与可靠退出；`gui::tests::messages` 2 项覆盖结构化错误/状态到中文可操作文本且隐藏内部诊断；`gui::leave::tests` 3 项覆盖未保存离开的取消、放弃和保存失败。
- 过滤器核对：请求中的 `gui::error_mapping::tests` 与 `gui_tests` 均实际执行 0 项，不能记为通过；源码模块路径分别为 `gui::tests::messages`（2 项）与 `gui::tests`（18 项），改用正确过滤器后均通过。其余 GUI 过滤器分别为 18、2、5、3 项，均 0 failed。
- WU5 集成组合：`color_extraction_workflow` 2、`edit_workflow` 4、`production_workflow` 2、`application_workflow` 1、`shutdown_workflow` 2、`v1_acceptance` 3 项，均 0 failed；与 WU5-A 的真实轮廓 Insert/Replace、WU5-B 的混合固定 Frame/Plan/图元、WU5-C 的跨模式隔离闭环共同支持 WU5 自动化验收。
- 静态门禁：`cargo fmt --check` 与 `cargo clippy --all-targets --all-features -- -D warnings` 通过；记录更新后 `git diff --check` 通过。上述均为自动化纯逻辑/跨层证据，不改写为手工 GUI 操作证据。
- 工控机边界：继续引用用户对 `a970bb5` 的 GUI 手工确认。本步骤及 WU5-A/B/C 无新增生产 GUI 变化，因此无需新增工控机 GUI 复测；不推断未导出的逐项数据。

## Reviewer 检查点 B

- 结论：PASS，无 blocker、无 major。
- 监督者 git 核验：候选 `a8127e3` 的范围 `abbcff1..a8127e3` 仅包含 3 个测试文件和 3 个阶段文档，无 `src/`、`examples/` 或资格材料变化；核验时工作区干净。
- Reviewer minor-3 已修复并提交 `1bb8bbd`：`tests/production_workflow.rs::accepted_mixed_plan_pins_frame_identity_outputs_and_shape_primitives` 在检查结果字段前使用 `tokio::task::yield_now()` 条件等待 Latest Frame 的 `frame_id` 不同于接受 Frame，再保留前进断言，不依赖检查处理时长，无 sleep 或 wall-clock timeout。
- 其余 minor 均不阻塞：`tests/edit_workflow.rs::formal_graph_completes_edit_validate_test_save_and_return_home` 的第二次等待可能命中陈旧 Presentation；该问题在 WU5 前已存在且不影响 G5-1/2/3，本次不修改。颜色无图元已由图元恰为 4 个且 `source_stage_id` 全部为 shape 充分蕴含，不添加重复断言。

## WU6-A：最终质量门禁与可复现发布证据

- 候选：执行前分支 `pkg`、HEAD `efa95c43deef482f6dbca70a0a470f68a34be983`，工作区干净；本步骤不提交、不暂存，不完成阶段 7，也不启动最终 Reviewer。
- `cargo fmt --check`：通过，无输出。
- `cargo clippy --all-targets --all-features -- -D warnings`：通过，无告警。
- `cargo test --all-targets --all-features`：通过；监督者复跑并按全部 `test result` 汇总为 21 个测试目标共 522 passed、0 failed，其中 17 个目标执行了非零测试；未把 0-test example 目标记作测试通过数，也未将重复过滤执行相加。执行者原汇总 516 项遗漏了部分目标，未采用。
- `cargo run --release --example shape_qualification -- --group synthetic`：committed synthetic 14/14 通过。
- `cargo run --release --example shape_qualification -- --group tuning`：本机冻结 tuning 资产 4/4 通过。
- `cargo run --release --example shape_qualification -- --max-workload`：1280×720 Frame、8192 模板点、±16 px、±8°，release 用时 269.361 ms；保守峰值 18,624,512 bytes。
- `cargo run --release --example shape_qualification -- --cancellation`：11/11 取消检查点均 `partial_result=false`；最大延迟 0.152 ms（目标 250 ms，硬门禁 10,000 ms）。
- `cargo run --release --example shape_qualification -- --check-reports`：`shape qualification reports valid`；`qualification_images_read=false qualification_executed=false`。
- `nix build .#true-strike`：通过，成功构建 `true-strike-0.1.0` derivation；产生的 `result` 符号链接已删除。
- `git diff --check`：门禁执行后通过，无输出；`git status --short --branch` 当时显示分支 `pkg` 且工作区干净。
- 证据边界：未运行、恢复或绕过 qualification 分组，未读取 qualification 未跟踪图像，未修改资格历史、样本标签、冻结参数或 P2。上述性能与取消数值来自开发机，不是工控机数据；工控机证据仍仅为用户对 `a970bb5` 的既有确认。

## 最终 Reviewer

- 审查候选：`bcc51a1`，累计范围 `a970bb5..bcc51a1`；只读核对四份阶段文档、三份资格材料、阶段 7 测试、资格运行时和提交历史。
- 结论：PASS，无 blocker、无 major；阶段 7 可最终接受，v2 P0/P1 可发布，P2 不阻塞。
- Reviewer 唯一新增 minor 为发布证据头部仍写 WU6-B 待验收；已在最终记录提交前修正。
- 保留两项非阻塞：WU5 前既有 formal_graph 第二次等待可能命中陈旧 Presentation；工控机原始环境与测量明细未导出。两项均不影响阶段 7 验收结论。

## 批准偏差与遗留问题

- 偏差：无。
- 阻塞：无。
- 非阻塞：Reviewer B 指出 WU5 前既有的 `tests/edit_workflow.rs::formal_graph_completes_edit_validate_test_save_and_return_home` 第二次等待可能命中陈旧 Presentation；不影响 G5 证据，本阶段不修改。
- 非阻塞证据限制：用户已确认 `a970bb5` 完成阶段 7 所需工控机端到端、性能、取消、GUI 和 30 分钟运行且无异常，但原始环境参数、逐项测量、资源曲线、定期采样和操作流水未导出。
- 范围外：P2-1～P2-3 属阶段 8/9，未实施且不阻塞；WU1 已确认 P0/P1 无隐式依赖。
- 最终 Reviewer：PASS，无 blocker/major；阶段 7 可最终接受，v2 P0/P1 可发布。

## DF-1：修复 WU0 基线静态检查与报告路径

- 状态：完成；提交 `653af99`。
- 变更：删除测试属性后的空行；将私有 `LocalRoiSource` 变体机械重命名为 `NewColor`、`NewShape`、`ExistingColor`、`ExistingShape`；测试在构造 `Shell` 时设置 `new_stage_editor`；三个只读报告常量指向 `docs/plan/v2/qualification/`。
- 行为影响：无 GUI 文本、布局、交互、状态分支或数据变化；不影响 `a970bb5` 工控机证据，无需用户复测。
- 复验：`cargo fmt --check`、Clippy、515 项全量测试、报告只读检查和 Nix 构建均通过；未运行 qualification 分组；Nix `result` 符号链接已移除。
