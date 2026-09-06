# v2.1 功能执行日志

## 1. 实时基线

- 记录时间：2026-09-01（WU0 执行环境）
- 分支：`v2_1`
- HEAD：`d3f6182e349f3148e00c85ec341f796e4afed7f3`
- WU0 开始前工作区：`git status --short` 无输出；无已跟踪或未跟踪改动
- 既有测试基线：`cargo test --all-targets --all-features` 通过（WU0 前运行，全部目标零失败）
- WU0 不修改生产代码或测试。

## 2. 工作单元状态

| 项目 | 状态 | 证据 |
| --- | --- | --- |
| WU0 | 完成 | 监督者已验收；正式规约更新、C01～C25 覆盖矩阵、`git diff --check` 通过 |
| WU1 | 完成 | 监督者已验收；工厂枚举/按稳定 ID 打开、direct-v4l errno 分类、单会话 Actor、资源释放与竞争测试通过 |
| WU2-A | 完成 | 监督者已验收；启动解耦、可靠枚举、双参数模式事务、失败清理、活动会话、首帧守卫与最小 GUI Option 桥接 |
| WU2-B | 完成 | 监督者已验收；ReturnHome/Shutdown 严格顺序、Store 会话隔离、WU1 过渡协议删除及全量回归通过 |
| Reviewer 检查点 A | 通过 | Reviewer 无 blocker/major；tracing 与 errno 分类发现已修复并复验 |
| WU3 | 完成 | 监督者已验收；Home 本地六态、可靠枚举/刷新/选择、双参数连接、错误与迟到响应测试通过 |
| 用户手工测试门禁 A | 完成（1 项未验证） | 用户在开发机+开发摄像头执行；除后端初始化失败场景无法制造外，其余项目通过 |
| WU4 | 完成 | 监督者已验收；`gui::tolerance` 确定性映射/识别及两个表单状态与逐字段保持测试通过 |
| WU5 | 完成 | 监督者已验收；两算子简化/详细与整数百分比 GUI、本地零 Task 更新及单 ReplaceStageParameters 保存 |
| WU6 | 完成 | 监督者已验收；目录驱动统一入口、已知/未知分派、失败保留与 StageId 快照观察协议 |
| WU6-R | 完成 | 监督者已验收；两条新 Shape 取消消息统一清理/权威恢复，151 项 GUI 测试通过 |
| Reviewer 检查点 B | 通过 | 最终复审无 blocker/major；所有 material findings 已解决 |
| WU7 | 完成 | 用户确认原清单其余项及 WU7-R 两项复测全部通过；最终自动门禁通过 |
| WU7-R | 完成 | 监督者已验收；slider+ASCII 整数输入、非法输入保护及新增阶段 ROI 隔离，155 项 GUI 测试通过 |
| 最终 Reviewer | 通过 | PASS；无 blocker/major，2 项文档 P2 已修正 |

## 3. 逐项覆盖矩阵

“自动化证据”栏指定后续必须提供的具体测试位置/断言；WU7 应回填最终测试函数名，不得以“全量测试”替代。手工项必须由用户执行。

| ID | 正式要求 | 实现位置 / WU | 自动化证据 | 用户手工证据 |
| --- | --- | --- | --- | --- |
| C01 | 启动不创建/打开摄像头，Home + Running 不等首帧 | `src/lifecycle.rs::{start_application_with_camera_factory, StartedApplication}`；WU2 | `app_controller_startup_with_no_devices_is_running_home_without_camera_actor_or_open`；`lifecycle::tests::startup_exposes_formal_editor_catalog` | 门禁 A-1、A-2 |
| C02 | 工厂阻塞枚举稳定 ID/名称，枚举不打开或占用 | `src/camera/adapter.rs::CameraDeviceFactory`、`nokhwa_adapter.rs`、`fake.rs`；WU1 | `session_model::repeated_enumeration_is_stable_and_performs_zero_open_or_occupancy` 断言两次稳定枚举、open=0、occupied=0；生产枚举仅使用 v4l context/sysfs | 门禁 A-3 |
| C03 | 打开错误封闭分类且不解析 diagnostic | `src/camera/adapter.rs`、`nokhwa_adapter.rs`；WU1 | `camera::nokhwa_adapter::tests::errno_mapping_is_structural_and_covers_stable_open_errors` 覆盖 errno 与 diagnostic 文本不影响分类；`camera::actor::tests::failures::typed_open_failures_respond_and_exit_without_frame_or_resource` 覆盖四变体 | 门禁 A-5、A-7 |
| C04 | 打开失败清理，单会话 Actor 不重启，新会话新 Actor | `src/camera/actor.rs`、`actor_tests.rs`；WU1 | `typed_open_failures_respond_and_exit_without_frame_or_resource`；`same_device_competes_then_new_actor_reopens_after_confirmed_close`；`different_devices_open_independently_and_release_both_leases`；`partial_initialization_failure_releases_lease_before_response_and_retry` | 门禁 A-5、A-6 |
| C05 | 枚举和打开均在独立阻塞执行环境，无重试 | camera factory 调用边界（WU1）及 App Controller driver（WU2） | `open::opens_selected_id_without_waiting_for_first_frame_and_runs_off_tokio`；`app_controller_enumeration_is_reliable_blocking_home_only_and_exactly_once_per_command`；`app_controller_modes_commit_only_after_open_and_match_the_active_session` | 连接失败后手动重试（A-8） |
| C06 | 枚举为可靠 App Controller 命令及明确 operation | `src/app_controller/message.rs`、`actor/driver.rs`；WU2 | `app_controller_enumeration_is_reliable_blocking_home_only_and_exactly_once_per_command`；`app_controller_enumeration_failure_has_one_reliable_response_and_returns_idle`；`app_controller_enumeration_is_rejected_outside_home_without_factory_call` | Home 刷新设备（A-1） |
| C07 | 进入模式携带路径和设备 ID，按配置→Plan→打开→原子提交 | `message.rs`、`actor/driver.rs`、`state.rs`；WU2 | `app_controller_config_load_and_validation_failures_perform_zero_camera_opens`；`app_controller_edit_and_production_open_failures_leave_home_no_session_empty_store_and_clean_actor`；`app_controller_modes_commit_only_after_open_and_match_the_active_session` | A-3、A-4、A-7 |
| C08 | 模式最多一个活动会话；首帧前 NoFrame | `state.rs`、`snapshot.rs` 及检查/提取守卫；WU2 | `app_controller_first_frame_guards_keep_inspection_and_affected_extractions_at_no_frame`；`inspection::invalid_mode_and_no_frame_never_contact_actor`；`color_extraction::guards_are_ordered_and_business_failures_leave_authoritative_state_unchanged` | A-4 |
| C09 | Store 启动为空、会话前后清空、旧帧不跨会话 | `src/frame_store.rs`、App Controller 模式事务；WU2 | `app_controller_startup_with_no_devices_is_running_home_without_camera_actor_or_open`；`app_controller_edit_and_production_open_failures_leave_home_no_session_empty_store_and_clean_actor`；`latest_frame_store_is_empty_between_mode_sessions_and_after_return_home`；三个严格 shutdown 顺序测试均断言终态 Store 为空 | WU7-8 |
| C10 | ReturnHome 等设备释放→清 Store→Home→检查取消，之后响应 | `actor/driver.rs` ReturnHome 异步 pending/internal 完成路径；WU2 | `return_home_strict_order_clears_store_cancels_before_response_and_preserves_fifo`：stop barrier 前保持旧模式/旧帧；释放后在取消回调中观察 Home+空 Store，响应仍未完成；同一工厂另一 Actor 可先成功打开；FIFO 后继未越过；Home→Home 不重复取消 | A-6、WU7-8 |
| C11 | Shutdown 有会话先停相机，无会话跳过，再取消检查并关闭 | `src/app_controller/actor/shutdown.rs`；WU2 | `shutdown_without_active_camera_skips_stop_and_follows_strict_component_order`；`shutdown_with_edit_camera_follows_strict_cleanup_order`；`shutdown_with_production_camera_follows_strict_cleanup_order`；`shutdown_is_unique_rejects_commands_and_terminates_after_components_close`；camera/worker/actor confirmation/deadline 确定性竞争测试 | WU7-8 |
| C12 | GUI 方案后枚举/选择/连接，本地六态，防重复操作 | `src/gui.rs`、`gui/update.rs`、`views.rs`；WU3 | `home_camera_initial_and_scheme_first_guards_have_no_candidates_or_commands`；`enumeration_success_failure_refresh_retention_and_disappearance_are_local`；`duplicate_selection_and_late_mode_response_do_not_restore_cleared_state`；`successful_entry_and_return_home_clear_devices_and_require_reselection` | 门禁 A-1～A-4、A-8 |
| C13 | GUI 类型化中文错误且失败可刷新/重连，不展示 diagnostic | `src/gui/texts.rs`、update；WU3 | `four_camera_open_errors_have_distinct_actionable_chinese_text`；`opening_failure_retains_path_devices_and_selection_and_late_results_are_ignored`；`enumeration_success_failure_refresh_retention_and_disappearance_are_local` | 门禁 A-5、A-7、A-8 |
| C14 | GUI 不持有工厂/句柄，候选只来自可靠响应 | `Shell` 与 Home view/update；WU3 | `home_camera_initial_and_scheme_first_guards_have_no_candidates_or_commands`；`enumeration_success_failure_refresh_retention_and_disappearance_are_local`（响应前无候选，候选仅为 `CameraDeviceSummary`） | 门禁 A-2、A-3 |
| C15 | 真实设备双实例与释放闭环 | WU3 后用户手工门禁 A；WU7 重复 | 不由 GUI 自动化替代；WU1/WU2 fake 竞争只作辅助 | 用户以 `cargo run --bin true-strike` 在开发机+开发摄像头执行：A-1～A-6、A-7 中设备不存在/模式不支持、A-8 通过；后端初始化失败未验证 |
| C16 | 百分比纯映射：颜色/轮廓公式、整数识别、单调性 | `src/gui/tolerance.rs::{color_tolerance_from_percent,color_tolerance_percent,shape_tolerance_from_percent,shape_tolerance_percent}`；WU4 | `tolerance_fixed_vectors_are_exact`、`tolerance_all_101_integer_percentages_round_trip`、`tolerance_adjacent_percentages_are_monotonically_more_permissive`、`tolerance_each_individually_deviated_field_is_custom` | WU7-4、WU7-5 |
| C17 | 百分比仅 GUI；默认 50%；自定义加载/切换零修改 | `edit_views.rs::color_form_view`、`shape_authoring_view.rs::view`、WU4 表单状态、`update_editing`/`update_extraction` 本地消息；WU4～WU5 | `tolerance_default_mapped_load_custom_load_and_local_switch_preserve_fields`、`tolerance_shape_default_mapped_custom_and_mode_switch_preserve_all_parameters`、`custom_tolerance_mode_switch_remains_custom_and_preserves_every_field` | WU7-2～WU7-5 |
| C18 | 主动改百分比只替换三字段，详细模式保留全部权威字段 | `color_form_view`/`shape_authoring_view::view` 模式分支；`Set*TolerancePercent` → WU4 `set_tolerance_percent`；WU4～WU5 | `setting_color_tolerance_changes_only_three_mapped_fields`、`setting_shape_tolerance_changes_only_three_mapped_fields`、`tolerance_mode_and_percent_messages_are_local_and_preserve_nonmapped_fields` | WU7-3、WU7-5 |
| C19 | 提交仍为一次 ReplaceStageParameters 和 draft_version 协议 | `update_editing::SubmitStageParameters`、`update_extraction::SubmitShapeParameters` → `SubmitMutation`；既有 `ModifyObservation` 响应/快照协议；WU5 | `tolerance_mode_and_percent_messages_are_local_and_preserve_nonmapped_fields`（本地零 Task/零在途）；`each_submit_constructs_exactly_one_mutation`；既有 GUI modify response/snapshot 回归 | WU7-3～WU7-5 |
| C20 | 新增候选完全来自目录，保持顺序/显示名/OperatorId，初始不选 | `edit_views::edit_content`、`operator_editor::{choices,OperatorChoice}`；WU6 | `catalog_choices_preserve_injected_order_display_names_and_typed_ids`、`only_specialized_new_stage_operators_are_enabled` | WU7-6、WU7-7 |
| C21 | 两已知算子进入专用流程且默认 50%，无重复旧入口 | `Message::{SelectNewOperator,AddSelectedOperator}`、`update_extraction::update_extraction`；WU6 | `begin_new_shape_resets_stale_existing_values_once_to_production_defaults`、`only_specialized_new_stage_operators_are_enabled`；结构断言：`BeginNewColor`/`BeginNewShape` 消息已删除 | WU7-2、WU7-6 |
| C22 | 未知专用表单项显示但禁用，不伪造参数 | `operator_editor::supports_new_stage`、`edit_views::edit_content`；WU6 | `catalog_choices_preserve_injected_order_display_names_and_typed_ids`、`only_specialized_new_stage_operators_are_enabled` | WU7-7 |
| C23 | 新增成功观察目标版本后按新 StageId 选择；失败完整保留 | `Shell::{pending_insert_stage_id,shape_form_provenance}`、`update::complete_pending_insert`、`refresh::latest_values`、`ShapeAuthoringState`；WU6 | `color_insert_actual_modified_and_refresh_orders_select_authoritative_stage_id`、`modify_failure_keeps_pending_new_stage_state_for_explicit_retry`、`new_stage_legal_path_rejects_every_duplicate_and_selects_only_after_observation`、`new_shape_insert_failure_allows_explicit_retry_and_view_cancel_clears_everything` | WU7-6、WU7-7 |
| C24 | 集成回归和配置保存重载保持具体参数 | WU7；受影响集成测试 | `production_workflow::{production_graph_completes_the_no_gui_workflow,accepted_mixed_plan_pins_frame_identity_outputs_and_shape_primitives}`；`edit_workflow::{typed_reference_and_stage_identity_survive_name_save_reload_cycle,formal_graph_completes_edit_validate_test_save_and_return_home,real_shape_loop::real_shape_extraction_commits_only_complete_insert_and_identity_preserving_reextract,shape_save::shape_save_reload_test_and_production_preserve_template_and_plan_gate}`；`edit_workflow_stage2::invalid_reference_draft_is_staged_but_rejected_by_validation_save_and_test` | WU7-5、WU7-6、WU7-8 |
| C25 | 最终规约、实现、证据一致且无废弃入口/无关改动 | 本矩阵、正式规约、累计 diff；WU7 | `cargo fmt --check`、Clippy `-D warnings`、全目标全特性 565 项、专项回归、`git diff --check` 均通过；生产代码无旧 Camera start 协议、`BeginNewColor`/`BeginNewShape`、默认 `/dev/video0` 或 GUI camera factory/handle | 用户 8 项结果与最终 Reviewer 结论待取得 |

## 4. 验证、Reviewer 与偏差记录

- WU0 基线测试：通过。
- WU0 文档验证：见本次执行报告；无批准偏差。
- WU0 已由监督者验收；无单独 Reviewer 门禁，本计划 Reviewer 检查点 A 在 WU2 完成后执行。
- 用户手工测试：尚未开始；不得据此宣称摄像头或 GUI 实机流程通过。
- 遗留问题：无 WU0 规约层未决产品或架构问题；实现风险由各 WU 按矩阵验证。
- WU1 自动化验证：`cargo test camera` 通过；direct-v4l 在 Device、格式、MmapStream 分配及 STREAMON 边界保留 raw errno，未解析 diagnostic。
- WU1 过渡项已在 WU2-B 删除：`CameraDeviceFactory::start()`、Camera Actor `start()`/Start 消息及 `StartCameraResponse`、`CameraStartRejectReason`、`RestartNotSupported` 均无残留；所有会话显式 `open(device_id)`。
- WU1 已由监督者验收；真实设备行为仍等待计划中的用户手工测试。
- WU2 首次委派未产生文件修改或验证结果；监督者已重新规划为顺序 WU2-A/WU2-B，完成 WU2-B 前不提交中间状态。
- WU2-A 首次拆分委派因协调重构超出执行窗口而撤销全部局部编辑，未产生实现或验证结果。
- 用户批准使用默认 Worker 模型 `openai-codex/gpt-5.6-sol` 的 high 思考强度和更长执行窗口重新执行 WU2-A。
- WU2-A 批准的 shutdown 最小接缝 `active_camera_session: Option<_>` 已在 WU2-B 扩展为完整严格顺序；原有 None/Some 边界测试已改名并增强为组件阶段顺序、Store 清理和 Terminated 断言。
- WU2-B 实现证据：ReturnHome 使用 pending/internal 异步完成边界，顺序为 stop/确认释放→清 Store→提交 Home/释放会话→取消旧检查→完成命令并响应；Shutdown 对 None/Some 分流后按相机→检查 Idle→worker→actor→Store/AppState→Terminated；模式进入前、打开失败、ReturnHome 与 shutdown 均清理 Store；旧过渡协议已删除。监督者已验收。
- WU2-A 验证：`cargo fmt --check`、`cargo test app_controller`（75 个匹配测试通过）、`cargo check --all-targets --all-features`、`git diff --check` 均通过；`git diff --cached --name-only` 无输出。监督者已验收。
- WU2-B 验证：`cargo test --all-targets --all-features`（479 个库测试及全部集成/示例测试通过）、`cargo fmt --check`、`cargo check --all-targets --all-features`、`cargo clippy --all-targets --all-features -- -D warnings`、`git diff --check` 均通过；`git diff --cached --name-only` 无输出。监督者已验收。
- Reviewer 检查点 A 聚焦修复：生产枚举完成后记录有界的稳定设备摘要；设备打开、格式、参数及 stream 初始化边界记录底层 `io::Error`、raw errno 和操作阶段，diagnostic 不进入 GUI/响应且不参与分类。
- Reviewer 检查点 A 聚焦修复：errno 分类保持 `EBUSY`/`ENOENT`/`ENODEV` 优先，仅格式/参数操作的 `EINVAL`/`ENOTTY` 归为 `UnsupportedMode`，`EIO` 等其余后端错误回退 `BackendInitializationFailed`；纯单元测试、Clippy 和 diff-check 通过。
- Reviewer 检查点 A 结论：PASS，无 blocker/major。保留到 WU7 的 report-only 风险：采集中途故障诊断、ReturnHome 无独立停止截止、`camera_probe` 仍使用 nokhwa、两个 actor 测试卫生及 shutdown 额外拒绝分支覆盖；真实设备风险由用户门禁 A 验证。
- WU3 实现：Home 先选择方案，再可靠枚举/刷新、按稳定 ID 选择并以方案路径和设备 ID 进入编辑/生产；本地状态覆盖未选择、枚举中、可选择、打开中、已连接、失败，失败保留候选与选择，成功/返回 Home/模式变化/关机清理设备状态。
- WU3 自动验证：`cargo fmt --check`、`cargo test gui`（126 个匹配测试通过）、`cargo clippy --all-targets --all-features -- -D warnings`、`git diff --check` 通过；`git diff --cached --name-only` 无输出。监督者已验收。用户手工门禁 A 仍待用户执行，不宣称实机或 GUI 手工通过。
- 用户手工测试门禁 A：环境按用户要求记录为“开发机+开发摄像头”，不记录具体型号；命令 `cargo run --bin true-strike`。无摄像头启动、双实例 Home、方案选择不打开设备、首实例预览/检查、同设备占用、释放后刷新重连、设备不存在/模式不支持提示、失败后改选重试均通过。后端初始化失败场景当前无法制造，标记未验证并保留为 WU7 残余风险。
- WU4 实现：新增无 Iced 依赖的 `src/gui/tolerance.rs`，严格按百分比先转 f64、再除以 100 得到 p、再计算三个字段；反向枚举 0..=100 并调用同一正向函数逐字段精确比较。两个表单默认 50%，加载只识别 Mapped/Custom，本地模式切换不改参数，主动设百分比仅改三个映射字段；未接 GUI 控件或 mutation/update。
- WU4 自动验证：`cargo test tolerance`（11 个匹配测试）、`cargo test gui::form`（14 个匹配测试）通过；计划原过滤器 `cargo test gui::shape_form` 匹配 0 个测试，实际轮廓测试路径由 `cargo test gui::form::shape_form` 覆盖（5 个匹配测试）；fmt/clippy/diff 门禁通过。监督者已验收，C19 仍待 WU5。
- WU5 实现：颜色与轮廓编辑区增加简化/详细按钮；简化模式使用固定 `0..=100` 整数候选并明确显示 Mapped 百分比或“自定义”，详细模式保留全部原权威字段。模式与百分比消息只改本地表单并返回零 Task；显式更新仍走既有单次 `ReplaceStageParameters`、在途锁与 `ModifyObservation` 响应/快照协议。未实施 WU6。
- WU5 自动验证：`cargo test gui`（136 个库匹配测试及 1 个匹配集成测试）、`cargo clippy --all-targets --all-features -- -D warnings`、fmt/diff 门禁通过；监督者补跑 `cargo test --test edit_workflow_stage2`（1 项）通过。监督者已验收。
- WU6 实现：`OperatorEditorCatalog.entries` 通过 `operator_editor::choices` 保序映射为显示名和类型化 `OperatorId`；统一选择/添加消息按已知 ID 进入颜色或轮廓专用流程，未知项显示但禁用；原 `BeginNewColor`/`BeginNewShape` 顶层消息和按钮删除。Insert 在响应与目标 `draft_version` 快照均观察后，以记录的 `StageId` 选择并打开对应面板；失败保留选择和新增状态，取消/离开/关机清理且不提交 mutation。`cargo test gui`（138 个匹配测试）、`cargo test gui::operator_editor`（3 项）、`cargo test --test edit_workflow_stage2`（1 项）、Clippy/fmt/diff 门禁通过；监督者已验收。
- Reviewer 检查点 B 初审：FAIL。监督者核实两项 material finding：新 Edit 会话自动选中 Shape 阶段时未从权威参数重建 `shape_form`；新 Shape 提取或 Insert/Modify 失败后落入不可重试、不可取消的 Idle 面板。聚焦返工同时修正详细字段编辑后百分比状态陈旧，并补齐 C23 真实测试名/覆盖；未进入 WU7。
- Reviewer B 聚焦返工实现证据：`authoritative_shape_selection_rebuilds_form_across_sessions_without_touching_non_shape` 覆盖 reconcile 自动首选、跨会话权威重建及非 Shape 防提交；`new_extraction_failure_restores_retry_context_and_rejects_late_generation`、`new_insert_failure_restores_candidate_for_explicit_retry_or_cancel` 覆盖失败恢复、显式重试/取消和 generation 守卫；`detailed_tolerance_field_edits_recompute_only_mapped_percent_state_locally` 覆盖颜色/轮廓详细字段百分比即时识别。状态保持“聚焦返工中”，等待 Reviewer 复审。
- Reviewer B 第二次聚焦修正：新增 `ShapeFormProvenance(mode_session_id, stage_id, draft_version)`，仅在会话、选择或权威版本变化时重建 Shape 表单；同版本 presentation 快照保留未提交本地值。新 Shape CandidatePreview 的视图取消改走 `CancelNewStage`。C23 组合证据改为真实 `Message::Modified` + `refresh::latest_values` 路径。状态仍为“聚焦返工中”，等待最终复审。
- Reviewer B 最终复审：FAIL。Findings B/C 与 C23 实质覆盖已解决，但发现取消新 Shape 流程时 `shape_form_provenance` 未失效：若已有 Shape 阶段仍被选中，取消后同步因 provenance 相等而跳过，面板保留新增默认表单，后续“更新参数”可能覆盖权威参数。因同一检查点已完成两次聚焦返工，按执行政策停止自动重试并联系用户决策；WU7 未开始。
- 用户决策：选择 A。新增 WU6-R，由 fresh Worker 在保留已验证返工的前提下，仅修复取消新 Shape 后既有 Shape 权威表单恢复；完成后重新执行 Reviewer B。
- WU6-R 实现：新 Shape 默认表单替换时立即清空 `ShapeFormProvenance`；`CancelNewStage` 清理新增 editor、选择、pending StageId、颜色/Shape authoring、ROI/candidate 后，立即复用 `refresh::sync_shape_form_from_snapshot` 按当前 Edit snapshot 与选中 StageId 恢复完整权威 Shape 表单、display name 与 provenance，非 Shape/无选择保持默认且 provenance 为空。真实 GUI update 路径测试 `cancel_new_shape_immediately_restores_selected_authoritative_form_and_provenance`、`cancel_new_shape_candidate_preview_uses_the_same_immediate_authoritative_restore` 通过；`cargo fmt --check`、`cargo test gui`（149 项）、`cargo test --test edit_workflow_stage2`（1 项）、Clippy、diff-check 和无 staged 文件门禁通过。状态待监督者验收；Reviewer B 仍等待复审，不标 PASS。
- WU6-R Reviewer 复审：BLOCK。监督者核实 `CancelShapeAuthoring` 在新 Shape `Extracting` 上下文只清 authoring/ROI/editor，未清 picker/pending 且未从权威 snapshot 恢复已有 Shape 表单；安排 WU6-R 第一次聚焦返工。
- WU6-R 第一次聚焦返工：抽取 `cancel_new_stage` 统一清理与即时权威同步接缝，`CancelNewStage` 与新 Shape 上下文的 `CancelShapeAuthoring` 共用；已有阶段 `CancelShapeAuthoring` 保持局部取消语义。真实 update 回归 `cancel_in_flight_new_shape_restores_authority_and_drops_late_success_and_failure` 覆盖在途取消、完整清理、即时恢复及迟到 Candidate/失败仅解锁丢弃；`cancel_existing_shape_authoring_does_not_clear_new_stage_picker_state` 覆盖已有阶段不走全清。指定验证通过，WU6-R 状态仍为“待监督者验收”；Reviewer B 继续等待复审，不标 PASS。
- WU6-R 最终复审：PASS，无 blocker/major。监督者独立复跑 `cargo fmt --check`、`cargo test gui`（151 项）、`cargo test --test edit_workflow_stage2`（1 项）、`cargo clippy --all-targets --all-features -- -D warnings`、`git diff --check`，且无 staged 文件；WU6-R 与 Reviewer B 验收完成。保留 P2：在途取消短暂保持命令锁直到迟到响应完成；精确 generation 拒绝由既有状态单测覆盖。

- WU7 前置：累计修复提交 `4eebd54`；Reviewer B 最终结论 PASS、无 blocker/major。WU7 未执行 GUI 或真实设备操作。
- WU7 完整质量门禁：`cargo fmt --check` 通过；`cargo clippy --all-targets --all-features -- -D warnings` 通过；`cargo test --all-targets --all-features` 通过，共 21 个测试目标、565 项通过、0 失败（其中 3 个 example 目标无测试，另有 1 个 bin 目标无测试）；`git diff --check` 通过；`git diff --cached --name-only` 无输出。
- WU7 专项回归（均实际匹配至少一个测试）：`cargo test camera` 42 项/3 个有匹配测试的目标；`cargo test app_controller` 76 项/1 个目标；`cargo test --test production_workflow` 2 项；`cargo test --test edit_workflow_stage2` 1 项；`cargo test --test shutdown_workflow` 2 项；`cargo test operator` 59 项/2 个有匹配测试的目标；`cargo test tolerance` 14 项/1 个目标；`cargo test gui` 152 项/2 个有匹配测试的目标。全部 0 失败。
- WU7 覆盖矩阵审计：C01～C23 所列函数均在当前源码中真实存在；抽查其断言覆盖稳定枚举零 open/占用、结构化错误、模式原子提交、Store/释放顺序、GUI 本地状态、百分比逐字段保持、单 mutation、目录保序/未知项禁用及 StageId 版本观察/失败恢复。C24 已由泛称目标修正为当前真实集成测试函数；C25 已回填实际门禁与结构审计。C15 继续引用用户门禁 A 既有结果，其他手工栏仅引用门禁 A 或下列 WU7 待用户项，未用自动化替代 GUI 手工验收。
- WU7 规约一致性审计：`Architecture.md`、`UseCases.md`、`Messages.md`、`Resources.md`、`StateMachines.md`、`OperatorEditorCatalog.md`、`OperatorDescriptor.md` 与当前实现一致；百分比保持 GUI-only、默认 50%、映射/自定义零修改、目录只读注入、可靠摄像头命令及资源顺序均无明确文档遗漏，因此未修改正式规约。
- WU7 残留/范围审计：生产 `src/` 无 `BeginNewColor`/`BeginNewShape`、旧 `StartCamera`/`RestartNotSupported` 协议、默认 `/dev/video0` 硬编码、TODO/FIXME/todo!/unimplemented!/dbg!，GUI 无 camera factory/handle。`nokhwa_adapter` 的 `tracing::debug!` 是有意的后端诊断，不是遗留调试输出。历史 v1 计划仍记载旧协议，仅为历史文档。`examples/camera_probe.rs` 仍直接使用 nokhwa 并固定 `/dev/video0`，`examples/camera_stage5_verify.rs` 也含开发设备路径；均为 report-only example，按范围不修改。无重复新增入口或范围外功能。

## 5. WU7 用户手工验收清单（已完成）

准备：在开发机连接可用摄像头，以 `cargo run --bin true-strike` 启动；准备一份可正常加载且含颜色、轮廓阶段的 JSON，另复制为可写临时文件用于保存/重载。自定义场景可直接编辑副本：令颜色三个映射字段或轮廓三个映射字段偏离任一整数百分比组合，同时保持其余字段合法。添加失败可使用只读目录/文件、不可写保存路径或故意制造版本冲突；若环境无法稳定制造，记录“未验证”及原因，不得宣称通过。

1. **重复摄像头门禁 A**：启动两个实例；两者均先到 Home、选择方案但不连接；实例 1 连接同一真实设备并预览/检查，实例 2 再连接应显示占用且实例 1 不受影响；实例 1 ReturnHome 或退出后，实例 2 刷新并应成功连接。另验证不存在设备/不支持模式/失败后改选重试；后端初始化失败若无法制造则明确记未验证。预期：失败不退出、不残留“正在打开”，释放后可重连。
2. **两算子新建默认 50%**：在编辑模式分别选择 `color_mean_match`、`shape_template_match` 并进入新增表单。预期：两者简化模式均显示 50%，且详细字段分别等于颜色 15/0.10/0.10、轮廓 3.0/0.77/0.23。
3. **简化/详细切换零修改**：记录两算子的全部详细字段和未保存状态，往返切换简化/详细但不改百分比、不保存。预期：字段、草稿版本和未保存内容均不变化，不自动发送修改。
4. **自定义参数**：加载准备好的合法自定义 JSON，打开两个编辑器并往返切换。预期：简化模式显示“自定义”；进入/退出和切换不改任何字段，未主动保存时磁盘内容不变。
5. **0/50/100 保存重载**：两算子分别选择 0%、50%、100%，每次保存、返回 Home、重新加载。预期：颜色映射依次为 `(0,0,0)`、`(15,0.10,0.10)`、`(30,0.20,0.20)`；轮廓为 `(0,1,0)`、`(3,0.77,0.23)`、`(6,0.54,0.46)`；重载值不漂移，非映射字段不变。
6. **统一下拉新增颜色/轮廓**：仅通过统一算子下拉和添加按钮各新增一个阶段，完成表单、保存并重载。预期：无旧独立新增入口；显示名/算子类型正确，新 StageId 被选中，参数和阶段顺序重载后保持。
7. **无选择禁用与失败保留**：清空算子选择，确认添加按钮禁用；再选择算子、填写可辨识输入并制造一次添加/保存失败。预期：无选择时不能提交；失败后算子选择、输入和当前草稿保留，可修复原因后显式重试或取消。无法稳定制造失败时记录未验证及尝试方法。
8. **既有工作流**：在有效会话依次执行预览、测试检查、生产检查；在颜色/轮廓新增的预览或抽取阶段取消；执行 ReturnHome 后重新选方案/设备；最后分别从 Home 和活动模式退出。预期：预览/检查结果可见，取消不新增/覆盖阶段，ReturnHome 后设备释放且需重新枚举，退出不挂起；在途取消可能短暂保持 GUI 命令锁，可靠响应到达后应解除。

- WU7 用户手工结果：用户确认除以下两项外其余验收通过：简化容错度当前为枚举下拉，要求改为可精确编辑的滑动条；新增阶段框选期间仍显示此前阶段 ROI，要求新增开始即隐藏、取消恢复、提交后显示新阶段 ROI。
- WU7-R 组件决策：查阅 Iced 0.14 API，内建 `slider` 和 `text_input`，无组合式可编辑数值滑条；按用户选择 1A 使用两个内建组件组合，不引入 `iced_aw`/`iced_ui` 等新依赖，范围保持整数 0..=100。
- WU7-R 自动证据：新增/更新 `color_tolerance_integer_input_maps_and_invalid_input_preserves_authority`、`shape_tolerance_integer_input_maps_and_invalid_input_preserves_authority`、`locked_tolerance_slider_and_input_messages_are_inert`、`new_stage_selecting_dragging_and_candidate_hide_authoritative_roi_until_cancel`，GUI 共 155 项通过。`cargo fmt --check`、`cargo test gui`、`cargo test tolerance`、`cargo test --test edit_workflow_stage2`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets --all-features`、`git diff --check` 通过且无 staged 文件；监督者复跑 GUI 测试并验收。用户仍需复测滑条/输入与新增阶段 ROI 两项。
- WU7-R 用户复测：容错度 0～100 滑条+整数输入及新增阶段 ROI 隔离均通过；用户此前已确认 WU7 其余验收通过。WU7 用户手工验收完成。
- 最终自动门禁：监督者在提交 `9621dff` 后运行 `cargo fmt --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets --all-features`、`git diff --check`，全部通过；测试后工作区恢复为 clean。
- 最终 Reviewer：PASS，无 blocker/major、无 unresolved material finding。两项 report-only P2 已收尾：计划中的目录路径修正为 `src/scheme/editor_catalog.rs`；WU7-R 状态同步为用户复测通过。本轮功能实现、自动门禁和用户手工验收完成。

## 6. WU7 已知残余风险

- 真实后端初始化失败仍未验证；这不是自动化失败。
- 采集中途故障采用致命策略，真实设备上的故障与诊断尚未验证。
- ReturnHome 相机停止没有独立 deadline，异常后端可能导致等待无界。
- `examples/camera_probe.rs` 仍为 nokhwa + 固定 `/dev/video0` 的 report-only 工具；未纳入生产路径，也未按本 WU 修改。
- 在途取消需等待可靠响应，期间 GUI 会短暂保持命令锁；迟到响应的 generation 丢弃已有自动化覆盖。
