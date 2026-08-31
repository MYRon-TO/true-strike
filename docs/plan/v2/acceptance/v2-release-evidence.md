# v2 发布证据

> 状态：阶段 7 已完成并通过最终 Reviewer；WU6-A 门禁记录提交 `2b4c2d4`，WU6-B 收口提交 `07262b1`。下表保留逐项证据，不以 522 passed 汇总替代映射。

## 1. 范围与规约

- 候选基线：分支 `pkg`；WU0 基线 `a970bb5a9a0ff2e05f9f2c77c706bc04a9a0f651`，WU0/DF-1 记录提交 `653af99`、`9d387c4`。
- 发布范围：`docs/core/Scope/v2.md` §4～§11、§13 定义的 P0、P1 与验收要求；阶段 7 冻结功能，不新增用户功能。
- 审计方法：逐项对照正式规约、实现文件/符号和具名测试；WU0 的 515 项汇总不作为逐项证据。

### 1.1 P0/P1 可追溯表

| 范围项 | 正式规约 | 实现符号或文件 | 具体证据 | 状态 |
| --- | --- | --- | --- | --- |
| P0-1 配置格式 v2 与显示名称 | `Scope/v2.md` §5；`Contract/ConfigFileFormat.md`；`Contract/SchemeAndOperators.md` | `src/scheme/{codec,model,mutation,manager}.rs` | `tests/config_codec.rs::version_and_stage_display_name_wire_contract_is_strict`、`encode_is_canonical_validated_and_round_trips`；`tests/config_domain.rs` | 已覆盖；G2-1～G2-3 关闭 |
| P0-2 判定引用下拉 | `Scope/v2.md` §6；`Contract/SchemeAndOperators.md` 的 DecisionRule/DecisionField | `src/gui/{expression,reference_candidates}.rs`；`src/scheme/{expression,validation}.rs` | `gui::expression_tests::equality_and_ordering_constraints_cover_all_operators_without_conversion`、`local_reference_resolution_distinguishes_valid_invalid_and_unknown_types`；`tests/edit_workflow_stage2.rs::invalid_reference_draft_is_staged_but_rejected_by_validation_save_and_test` | 已覆盖；G2-4 关闭 |
| P0-3 无彩色 Hue | `Scope/v2.md` §8；`Operators/ColorMeanMatch.md` 的无彩色判定 | `src/scheme/operators/color_mean_match.rs` | `color_mean_match_tests::achromatic::target_thresholds_are_inclusive_and_target_only`、`ignored_hue_skips_only_hue_condition_and_keeps_hue_outputs`、`chromatic_target_uses_shortest_circular_hue_distance` | 已覆盖 |
| P0-4 ROI HSV 提取 | `Scope/v2.md` §7；`Contract/ExecutionAndCancellation.md` 的提取命令；`Operators/ColorMeanMatch.md` | `src/app_controller/actor/{driver,driver_responses}.rs`；`src/scheme/operators/color_measurement.rs`；`src/gui/update.rs` | `app_controller::actor_tests::color_extraction::successful_response_observes_idle_and_preserves_draft_file_and_presentation`、`new_stage_source_extracts_without_an_existing_draft_stage`；`tests/color_extraction_workflow.rs` | 已覆盖；G3-1 关闭 |
| P1-1 轮廓表示与算法 | `Scope/v2.md` §9.1～9.4；`Operators/ShapeTemplateMatch.md` | `src/shape/`；`src/scheme/operators/shape_template_match/` | `shape_template_match::tests::execution::adapter_builds_from_parameters_and_executes_match_translation_nonmatch_and_determinism`；`relations::maximum_template_builds_immutably_and_oversized_declarations_fail_bounded` | 已覆盖；G3-2、G3-3 关闭 |
| P1-2 轮廓算子 | `Scope/v2.md` §9.5；`Contract/OperatorDescriptor.md`；`Operators/ShapeTemplateMatch.md` | `src/scheme/operators/shape_template_match/{mod,contracts}.rs`；`src/scheme/operators/mod.rs` | `shape_template_match::tests::descriptor::descriptor_is_complete_and_self_validating` | 已覆盖 |
| P1-3 ROI 提取、预览、确认 | `Scope/v2.md` §10；`Contract/UseCases.md`；`Contract/Messages.md` | `src/app_controller/actor/{driver,driver_responses}.rs`；`src/gui/{update,shape_authoring}.rs` | `tests/edit_workflow/real_shape_loop.rs::real_shape_extraction_commits_only_complete_insert_and_identity_preserving_reextract` 串联真实生产提取、单次 Insert/Replace、冲突不重试及最终草稿/保存重载字段级断言；GUI 单 mutation/取消零 mutation 由 `gui::update_tests::shape_confirm` 具名测试覆盖 | 已覆盖；G5-1 关闭 |
| P1-4 结果与可视化 | `Scope/v2.md` §11；`Contract/Messages.md` 的 Visualization/InspectionPresentation；`Operators/ShapeTemplateMatch.md` 的输出 | `src/scheme/operators/shape_template_match/{mod,contracts}.rs`；`src/app_controller/snapshot.rs`；`src/gui/result_views.rs` | `tests/production_workflow.rs::accepted_mixed_plan_pins_frame_identity_outputs_and_shape_primitives` 串联接受时固定 Frame/Plan/身份、有序双算子输出及 shape 四类在界图元；Failed/Cancelled 无部分结果复用 `inspection_core::failed_and_cancelled_are_distinct_end_to_end_and_release_inputs` 与 `inspection::actor::tests::outcomes` | 已覆盖；G5-2 关闭 |
| P1-5 自动化回归与整机验收 | `Scope/v2.md` §13.1～§13.3；`docs/plan/v2/07-regression-acceptance.md` §4～§11 | `tests/`、各模块 `*_tests.rs`；本发布证据 | WU0 门禁；本文矩阵；WU5-A/B/C 跨层闭环与 WU5-D GUI 纯逻辑组合；用户对 `a970bb5` 的工控机确认（§4） | P0/P1 逐项映射与 WU6 门禁完成；待最终 Reviewer |

规约一致性结论：对稳定字段、错误码、单位、GUI 文本、固定 Frame、`StageId`、`ModeSessionId`、`draft_version`、候选所有权、Visualization 坐标和 Plan 身份，以及两个正式描述符的参数顺序、DecisionField、测量、图元、取消值和资源上限进行静态对照，未发现需要行为裁决的冲突；本 WU 未修改正式规约。

## 2. 阶段 7 自动化回归矩阵

“缺口”行的编号与 §2.6 唯一缺口清单一致。

### 2.1 配置与草稿

| 要求（阶段 7 §5.1） | 实现 | 具体自动化证据 | 状态 |
| --- | --- | --- | --- |
| 严格 v2 读写和版本拒绝 | `src/scheme/codec.rs` | `tests/config_codec.rs::version_and_stage_display_name_wire_contract_is_strict`、`strict_syntax_required_fields_and_outer_field_order_are_enforced`、`encode_is_canonical_validated_and_round_trips` | 已覆盖 |
| display_name 校验、修改、StageId 稳定 | `src/scheme/{model,mutation}.rs` | `scheme::mutation::tests::set_stage_display_name_validates_after_lookup_and_only_changes_the_name` 串联证明重复名称合法、StageId/DecisionRule/参数引用不变及三类非法名称原子拒绝 | 已覆盖；G2-1 关闭 |
| 插入、删除、移动、启停、替参、名称修改、保存 | `src/scheme/mutation.rs`、`manager.rs` | `scheme::mutation::tests::six_stage_mutations_each_produce_exactly_one_atomic_candidate`、`six_stage_mutation_failures_leave_the_complete_input_unchanged`；完整候选与输入快照逐案相等 | 已覆盖；G2-2 关闭 |
| 模板编解码、完整性、资源上限 | `src/shape/template.rs`；shape 参数验证 | `tests/config_codec.rs::malformed_shape_template_decodes_but_is_config_invalid`、`maximum_shape_template_round_trips_canonically_and_builds_a_plan`；`relations::template_codec_failures_share_external_code_and_keep_structured_reason` | 已覆盖 |
| 草稿冲突、响应/快照乱序、未保存确认 | `src/app_controller/actor/`；`src/gui/update.rs` | `app_controller::actor::tests::enter_edit::stage_display_name_modify_is_atomic_and_versioned_for_both_observation_orders` 覆盖两种观察顺序、冲突与最高版本收敛；`gui::leave::tests::{cancel_only_closes_confirmation,discard_clears_unsaved_before_continuation,save_failure_preserves_unsaved_and_original_intent}` 覆盖未保存确认取消、放弃及保存失败组合 | 已覆盖；G2-3 关闭 |
| 保存失败无 revision/draft_version/模板或草稿部分提交 | `src/scheme/{manager,storage}.rs`；App Controller driver | `app_controller::actor::tests::validate_draft::save_io_failure_preserves_revision_version_and_complete_draft_snapshot` 比较完整前后草稿；`scheme::storage::tests::write_failure_preserves_original` 直接断言失败时原目标字节不变 | 已覆盖；G2-3 关闭 |

### 2.2 表达式

| 要求（阶段 7 §5.2） | 实现 | 具体自动化证据 | 状态 |
| --- | --- | --- | --- |
| 多算子 DecisionField 候选 | `src/gui/reference_candidates.rs`；operator descriptors | `gui::reference_candidates::tests::formal_color_and_shape_fields_are_complete_and_exactly_type_filtered` 断言同一草稿 11 项正式字段全集、顺序和 Bool/Float64 上下文过滤 | 已覆盖；G2-4 关闭 |
| 上下文类型过滤 | `src/gui/expression.rs` | `gui::expression_tests::selected_paths_use_bool_for_root_and_logic_nodes`、`equality_and_ordering_constraints_cover_all_operators_without_conversion` | 已覆盖 |
| 禁用、删除、替换后的失效引用 | `src/gui/reference_candidates.rs` | `gui::reference_candidates::tests::statuses_preserve_original_ids_and_never_auto_select`（禁用/删除）及 `registered_operator_replacement_reports_field_missing_and_preserves_ids`（替换）逐案保留原 StageId/FieldId 并返回 invalid 状态 | 已覆盖；G2-4 关闭 |
| 完整静态类型和运行期求值 | `src/scheme/{validation,expression}.rs` | `tests/edit_workflow_stage2.rs::invalid_reference_draft_is_staged_but_rejected_by_validation_save_and_test`；scheme expression tests | 已覆盖 |
| 无隐式转换/自动引用修复 | 同上 | `gui::expression_tests::equality_and_ordering_constraints_cover_all_operators_without_conversion`、`stage_output_ref_round_trip_preserves_typed_ids_and_display_text_is_irrelevant` | 已覆盖 |

### 2.3 颜色

| 要求（阶段 7 §5.3） | 实现 | 具体自动化证据 | 状态 |
| --- | --- | --- | --- |
| 彩色目标圆周 Hue | `color_mean_match.rs` | `achromatic::chromatic_target_uses_shortest_circular_hue_distance` | 已覆盖 |
| 黑白灰忽略 Hue | 同上 | `achromatic::approved_rgb_samples_have_the_expected_classification`、`target_thresholds_are_inclusive_and_target_only` | 已覆盖 |
| 忽略 Hue 时 S/V 可拒绝 | 同上 | `achromatic::ignored_hue_skips_only_hue_condition_and_keeps_hue_outputs` | 已覆盖 |
| 提取与正式算子一致 | `color_measurement.rs`、`color_mean_match.rs` | `execution::operator_fields_are_identical_to_shared_measurement` | 已覆盖 |
| 应用候选只改 target | App Controller/GUI apply 路径 | `gui::color_extraction::tests::confirm_builds_one_replace_and_preserves_every_non_target_value` 对已有阶段逐字段比较前后 `roi`、`target`、`tolerance`；`gui::update_tests::forms::new_color_candidate_is_applied_only_to_the_insert_form` 对新建表单确认提取只替换 target，保留用户 ROI 与 tolerance | 已覆盖；G3-1 关闭 |
| tolerance 从不自动覆盖 | 同上 | 上述已有阶段测试保留原 tolerance；新建阶段测试在提取前写入非推荐用户 tolerance，确认后字段级保持不变 | 已覆盖；G3-1 关闭 |

### 2.4 轮廓

| 要求（阶段 7 §5.4） | 实现 | 具体自动化/报告证据 | 状态 |
| --- | --- | --- | --- |
| 提取成功和质量失败 | `src/shape/` | shape extraction 单元测试及 `actor_tests::shape_extraction::mapping::every_extraction_error_has_the_exact_closed_mapping_and_cancelled_is_fatal` | 已覆盖 |
| 新阶段先提取后插入 | App Controller + GUI new-stage editor | `real_shape_extraction_commits_only_complete_insert_and_identity_preserving_reextract` 在 NoFrame 与提取候选期间断言 draft_version=0 且 stages 为空，真实提取成功后仅一次完整 Insert；冲突不重试；`new_shape_confirmation_seam_builds_one_complete_insert_and_cancel_sends_zero` 覆盖取消零 mutation | 已覆盖；G5-1 关闭 |
| 重提取保持身份和容差 | App Controller + GUI existing-stage editor | 同一跨层测试以真实重提取候选仅提交一次 ReplaceStageParameters，字段级保持 StageId、display_name、OperatorId、enabled 与六项搜索/容差值，仅替换 search ROI、low/high 和 template；草稿快照、保存及重载均可观察；版本冲突后草稿完整不变且无自动重试 | 已覆盖；G5-1 关闭 |
| 平移、旋转、超限、破损、干扰 | shape matcher | `shape_qualification -- --group synthetic` 经 committed manifest 与当前提取/匹配生产实现逐样本通过 14/14：有限正负平移/旋转通过，超限平移/旋转、局部破损、额外干扰、相似错误图案不通过；未读取 qualification 图像 | 已覆盖；G3-2 关闭 |
| 输出、测量、DecisionRule、可视化 | shape adapter/descriptor | `descriptor_is_complete_and_self_validating`、`adapter_builds_from_parameters_and_executes_match_translation_nonmatch_and_determinism`、`completed_outcome_filters_outside_transformed_points_without_clamping_or_reclassification` | 已覆盖 |
| 最大输入和全部取消点 | shape codec/matcher | `qualification_runtime::tests::{maximum_fixture_uses_all_approved_limits,cancellation_covers_every_approved_class_without_partial_results}`；`--max-workload` 验证 1280×720、8192 点、±16 px、±8° 与 18,624,512 bytes；`--cancellation` 对 11 类观察点均 `partial_result=false`，最大 0.253 ms | 已覆盖；G3-3 关闭 |
| 相同输入确定性 | shape matcher | `adapter_builds_from_parameters_and_executes_match_translation_nonmatch_and_determinism` | 已覆盖 |

### 2.5 应用和并发

| 要求（阶段 7 §5.5） | 实现 | 具体自动化/手工证据 | 状态 |
| --- | --- | --- | --- |
| Home/Edit/Production 端到端 | `src/app_controller/` | `tests/application_workflow.rs::home_edit_unsaved_test_production_disk_save_reload_isolated_lifecycle` 串联 Home→Edit 未保存草稿测试→Home→Production 磁盘配置→Home→保存重载；测试/生产 Presentation 固定各自 ModeSessionId、Plan 阶段身份与相反判定结果 | 已覆盖；G5-3 关闭 |
| 提取串行和按钮锁定 | App Controller driver；GUI state | `shape_extraction::extraction_tests::blocked_extraction_pins_frame_processes_events_preserves_fifo_and_state`；`shape_response_wiring_retains_fixed_source_frame_and_busy_state_blocks_edits`；颜色对应 FIFO 测试 | 已覆盖 |
| 固定 Frame 和 Plan | frame store；Inspection Plan | `production_workflow::accepted_mixed_plan_pins_frame_identity_outputs_and_shape_primitives` 在接受后改写配置来源并等待 Latest Frame 前进，仍断言 Presentation 自持 metadata.frame_id 对应 Frame、接受响应 metadata、固定 Plan 身份/顺序/显示名，以及颜色+轮廓有序输出和 shape 独占四类在界图元 | 已覆盖；G5-2 关闭 |
| Busy、超时、取消、上一会话仍忙 | Inspection/App Controller actors | `inspection::actor::tests::timers::timeout_busy_and_session_cancellation_keep_original_identity_and_first_reason` 以受控时钟组合证明 Busy 保留同一 inspection_id、错误 ModeSessionId 不取消、超时首因固定；`app_controller::actor::tests::return_home::late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` 证明 ReturnHome 后旧事件过滤和新会话仍忙 | 已覆盖；G4-1 关闭 |
| ReturnHome 取消和旧事件过滤 | App Controller | `actor_tests::return_home::late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` | 已覆盖 |
| Camera/Worker/Actor 关机和释放 | lifecycle + actors | `shutdown_workflow::formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values`、`app_controller::actor::tests::shutdown::{shutdown_is_unique_rejects_commands_and_terminates_after_components_close,shutdown_wait_boundary_discards_all_late_inspection_events_until_idle_confirmation}` 证明 Camera→Worker→Actor 关闭确认边界及事件载荷 Frame 释放；`inspection::worker::tests::rejected_and_completed_tasks_release_frame_and_plan_resources_at_worker_boundaries` 以 Weak 引用证明拒绝/完成任务释放 Frame/Plan；actor outcome 资源与 shape 无部分结果测试覆盖 Presentation/临时执行资源 | 已覆盖；G4-2 关闭 |

### 2.6 唯一缺口清单（WU2～WU5）

| 编号/归属 | 预期行为 | 现有证据不足 | 建议测试位置 |
| --- | --- | --- | --- |
| G2-1 / WU2 | 重复 display_name 合法；修改名称后 StageId 与引用不变；非法名称拒绝 | 已由具名 mutation 串联测试关闭 | `scheme::mutation::tests::set_stage_display_name_validates_after_lookup_and_only_changes_the_name` |
| G2-2 / WU2 | 六类 mutation 各自原子，失败不产生局部草稿变化 | 已由成功完整候选表和失败完整输入快照关闭 | `scheme::mutation::tests::{six_stage_mutations_each_produce_exactly_one_atomic_candidate,six_stage_mutation_failures_leave_the_complete_input_unchanged}` |
| G2-3 / WU2 | 版本冲突及响应/快照两种顺序收敛到最高版本；保存 I/O 失败不提交 revision、draft_version、模板/草稿；未保存确认可靠 | 已由 enter_edit 顺序测试、保存 I/O 完整快照/原文件测试及既有未保存组合测试关闭 | `app_controller::actor::tests::{enter_edit::stage_display_name_modify_is_atomic_and_versioned_for_both_observation_orders,validate_draft::save_io_failure_preserves_revision_version_and_complete_draft_snapshot}`；`scheme::storage::tests::write_failure_preserves_original` |
| G2-4 / WU2 | 颜色+轮廓 DecisionField 全集且按上下文过滤；禁用/删除/替换后旧引用保留为 invalid，不自动修复 | 已由正式双算子全集/过滤测试及三类 invalid 状态保留测试关闭 | `gui::reference_candidates::tests::{formal_color_and_shape_fields_are_complete_and_exactly_type_filtered,statuses_preserve_original_ids_and_never_auto_select,registered_operator_replacement_reports_field_missing_and_preserves_ids}` |
| G3-1 / WU3 | 应用颜色候选只替换 target，新建/重提取都不自动覆盖 tolerance | 已由已有阶段完整参数前后比较及新建表单用户 ROI/tolerance 保留断言关闭 | `gui::color_extraction::tests::confirm_builds_one_replace_and_preserves_every_non_target_value`；`gui::update_tests::forms::new_color_candidate_is_applied_only_to_the_insert_form` |
| G3-2 / WU3 | committed synthetic 经生产提取/匹配路径覆盖有限位姿通过、超限/破损/干扰/相似错误图案失败 | committed manifest 14 个样本由当前代码逐样本 14/14 通过；包含正负有限平移/旋转及五类要求的拒绝样本 | `cargo run --release --example shape_qualification -- --group synthetic`；qualification 未执行 |
| G3-3 / WU3 | 最大合法输入受界；描述符列出的全部取消检查点返回 `Cancelled` 且不发布部分结果 | 最大工作量按 1280×720 Frame/模板搜索、8192 点、±16 px、±8° 和已声明资源公式受界；11 类确定性取消注入均无部分结果 | `shape::qualification_runtime::tests::{maximum_fixture_uses_all_approved_limits,cancellation_covers_every_approved_class_without_partial_results}`；`--max-workload`；`--cancellation` |
| G4-1 / WU4 | Busy、确定性超时、取消与旧会话仍忙组合遵守 ModeSessionId 和首因固定 | 已由受控时钟组合及 ReturnHome 会话组合关闭；Busy 元数据保持原 inspection_id，错误会话取消无效，Timeout 首因不被同会话取消覆盖 | `inspection::actor::tests::timers::timeout_busy_and_session_cancellation_keep_original_identity_and_first_reason`；`app_controller::actor::tests::return_home::late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels` |
| G4-2 / WU4 | Camera→Worker→Actor 关闭顺序可靠，候选 Frame、临时图像、距离变换和通道最终释放 | 已由真实生命周期关闭确认、晚到事件载荷 Weak 释放、Worker 拒绝/完成任务 Frame/Plan Weak 释放、actor 丢弃 outcome 资源及 shape 取消无部分结果共同关闭；未暴露生产内部缓冲 | `shutdown_workflow::formal_graph_shutdown_releases_core_resources_without_waiting_for_retained_values`；`app_controller::actor::tests::shutdown::shutdown_wait_boundary_discards_all_late_inspection_events_until_idle_confirmation`；`inspection::worker::tests::rejected_and_completed_tasks_release_frame_and_plan_resources_at_worker_boundaries`；`inspection::actor::tests::outcomes::arbitration::presentations_own_resources_but_discarded_cancelling_payloads_release_them`；`shape::qualification_runtime::tests::cancellation_covers_every_approved_class_without_partial_results` |
| G5-1 / WU5 | 新轮廓先成功提取再一次插入；重提取应用保持 StageId、display_name、OperatorId、enabled 与六项搜索/容差值，只替换 ROI、阈值和 template；失败/取消零 mutation，冲突不重试 | 已由真实生产 shape 闭环及 GUI 单 mutation seam 关闭；NoFrame/候选期无半成品，Insert/Replace 冲突完整快照不变，最终草稿/保存/重载逐字段一致 | `tests/edit_workflow/real_shape_loop.rs::real_shape_extraction_commits_only_complete_insert_and_identity_preserving_reextract`；`gui::update_tests::shape_confirm::{new_shape_confirmation_seam_builds_one_complete_insert_and_cancel_sends_zero,existing_confirmation_is_one_replace_and_preserves_identity_enabled_and_six_values}` |
| G5-2 / WU5 | 混合 Plan 固定一次 Frame；Presentation 图元坐标及 source StageId 归属正确；草稿后改不改变已接受 Plan 身份 | 已由具名生产跨层测试关闭：接受后配置来源显示名/顺序改变且 Latest Frame 前进不改变 metadata、固定 Frame 或 Plan identities；stage_outputs 按 color/shape 顺序，color 零图元，shape 恰好四类且全部归属 shape StageId、坐标在界 | `tests/production_workflow.rs::accepted_mixed_plan_pins_frame_identity_outputs_and_shape_primitives` |
| G5-3 / WU5 | 自动化闭环遍历 Home→Edit（未保存草稿参与测试）→Production→ReturnHome，旧会话不污染 | 已由具名应用闭环关闭：未保存阶段名和 AlwaysPass 立即进入 Test Plan；放弃后 Production 从磁盘得到原阶段名及 Fail，模式会话身份不同；随后保存→Home→重载得到 revision 2。ReturnHome 晚事件过滤复用 `app_controller::actor::tests::return_home::late_old_event_is_filtered_and_new_session_is_busy_while_old_cancels`，活动检查关机复用 `shutdown_workflow` 与 App Controller shutdown 具名测试，无隐式重试 | `tests/application_workflow.rs::home_edit_unsaved_test_production_disk_save_reload_isolated_lifecycle` |

## 3. 轮廓资格

- 权威材料：`docs/plan/v2/qualification/shape-qualification-report.md`、`shape-samples.md`、`shape-tuning-report.md`。
- 历史证据保持不变：首次 held-out 分类 2/4 通过；确认采集平移错误后，唯一一次用户授权重试 4/4 通过。
- 阶段 4 参考工控机门禁由用户明确豁免；开发机性能和取消数据不是参考工控机证据。
- qualification 执行次数已消耗，`--group qualification` 永久关闭；WU6 未运行、恢复或绕过该分组。
- WU6 当前只运行 synthetic 14/14、tuning 4/4、最大工作量、取消和 `--check-reports`；报告检查明确 `qualification_images_read=false qualification_executed=false`。资格文件及首次 2/4、唯一授权重试 4/4、设备豁免历史均未修改。

## 4. 工控机确认

用户确认提交 `a970bb5` 已在工控机上运行阶段 7 所需测试，运行状态良好、未发现异常。该确认作为参考工控机端到端、单次性能、取消、GUI 手工检查和 30 分钟连续运行验收已完成的证据。

数据来源仅为用户确认；原始数据未导出。本文不推断环境参数、逐项测量值、执行时间、取消延迟、资源曲线、采样或操作流水；也不表示阶段 4 资格样本曾在工控机重新执行。

## 5. 质量门禁

### 5.1 WU6-A 最终候选门禁

候选为执行门禁前分支 `pkg` 的 HEAD `efa95c43deef482f6dbca70a0a470f68a34be983`；执行前工作区干净。本记录只形成最终候选门禁证据，不完成阶段 7，也不启动最终 Reviewer。

| 命令 | 结果 | 可复现摘要 |
| --- | --- | --- |
| `cargo fmt --check` | 通过 | 无输出。 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过 | 无告警。 |
| `cargo test --all-targets --all-features` | 通过 | 监督者复跑并按全部 `test result` 汇总为 21 个测试目标共 522 passed、0 failed；17 个目标执行非零测试。0-test example 目标未计为测试通过，未叠加重复过滤执行。 |
| `cargo run --release --example shape_qualification -- --group synthetic` | 通过 | committed manifest 的 synthetic 14/14 通过。 |
| `cargo run --release --example shape_qualification -- --group tuning` | 通过 | 本机冻结 tuning 资产 4/4 通过。 |
| `cargo run --release --example shape_qualification -- --max-workload` | 通过 | 1280×720、8192 点、±16 px、±8°；269.361 ms；保守峰值 18,624,512 bytes。 |
| `cargo run --release --example shape_qualification -- --cancellation` | 通过 | 11/11 检查点均 `partial_result=false`；最大延迟 0.152 ms，低于 250 ms 目标和 10,000 ms 硬门禁。 |
| `cargo run --release --example shape_qualification -- --check-reports` | 通过 | `shape qualification reports valid`；`qualification_images_read=false qualification_executed=false`。 |
| `nix build .#true-strike` | 通过 | 成功构建 `true-strike-0.1.0` derivation；`result` 符号链接已删除。 |
| `git diff --check` | 通过 | 门禁执行后无输出。 |
| `git status --short --branch` | 通过 | 门禁执行后为分支 `pkg`，工作区干净。 |

证据边界：未运行、恢复或绕过 qualification 分组，未读取 qualification 未跟踪图像，未修改资格历史、样本标签、冻结参数或 P2。269.361 ms 与 0.152 ms 均为开发机数值，不是工控机数据；§4 的工控机证据仍仅对应用户确认的 `a970bb5`，无原始明细。

### 5.2 WU0/DF-1 历史门禁

- `cargo fmt --check`、Clippy 通过；`cargo test --all-targets --all-features` 为 515 passed、0 failed。
- `--check-reports` 报告有效且未读资格图像、未执行 qualification；Nix 构建成功并移除 `result`。
- 该历史结果不替代 WU6-A 的 522 项最终候选门禁，也不替代本文逐项映射。

### 5.3 WU3 开发机证据

- `cargo test color`：52 passed；`cargo test shape`：相关目标合计 127 passed（lib 116、`config_codec` 2、`edit_workflow` 2、`inspection_core` 7）；`cargo test --test inspection_core`：12 passed。
- synthetic：committed manifest 14/14 逐样本通过；tuning：本机 ignored 冻结资产存在，4/4 通过。未运行 qualification。
- 最大工作量：1280×720 Frame/模板搜索、8192 点、±16 px、±8°，保守峰值 18,624,512 bytes，开发机 release 265.170 ms；该值不是工控机数据。
- 取消：11/11 已批准观察类别均 `partial_result=false`，最大观察延迟 0.253 ms；开发机数据，不替代工控机确认。
- `--check-reports`：通过，明确 `qualification_images_read=false qualification_executed=false`；格式、Clippy、diff 检查通过。

### 5.4 Reviewer 检查点 A

- 累计范围：WU2～WU4，提交 `2deca78`、`fc4de10`、`7dd1913` 及对应记录提交。
- Reviewer：PASS，无 blocker、无 major；确认 G2-1～G4-2 的测试有效、无 sleep、无生产语义或资格历史变化，可进入 WU5。
- 监督者复验：`cargo test scheme` 118 项、`cargo test inspection::actor::tests` 22 项通过；累计 `src/` 变化只有 6 个测试文件。
- 监督者再次执行 synthetic 14/14、tuning 4/4、最大工作量、11/11 取消和报告检查全部通过；qualification 图像未读、qualification 未执行。

### 5.5 WU5-D GUI 纯逻辑与 WU5 集成

- GUI 纯状态/视图辅助回归：`gui::update_tests` 18、`gui::roi::tests` 2、`gui::preview_geometry::tests` 5、`gui::leave::tests` 3、`gui::tests` 18、`gui::tests::messages` 2 项通过，覆盖命令锁定、颜色/轮廓候选失效与取消、ROI/图元及固定 Frame 几何、结构化中文错误映射、未保存离开确认和可靠退出。此证据不声称手工 GUI 操作验收。
- 原请求过滤器 `gui::error_mapping::tests` 与 `gui_tests` 各执行 0 项，未记为通过；核对源码后使用真实模块路径 `gui::tests::messages` 与 `gui::tests`，分别通过 2、18 项。
- WU5 组合回归：`color_extraction_workflow` 2、`edit_workflow` 4、`production_workflow` 2、`application_workflow` 1、`shutdown_workflow` 2、`v1_acceptance` 3 项通过；与 G5-1～G5-3 已登记证据共同支持 WU5 自动化验收。
- WU5-D 的格式、Clippy 与 diff 检查通过；未新增测试或修改生产/GUI 代码，未运行 qualification。Reviewer 检查点 B 已 PASS；Latest Frame 确定性等待加固提交为 `1bb8bbd`。

## 6. P2 状态与无隐式依赖审计

| P2 项 | 实施状态/正式归属 | P0/P1 无隐式依赖证据 | 结论 |
| --- | --- | --- | --- |
| P2-1 单实例 | 未实施；`Scope/v2.md` §4，阶段 8 | lifecycle/App Controller 测试以进程内 actor 启停为边界；P0/P1 配置、编辑、检查测试无需实例锁或锁错误 | 不阻塞，无隐式依赖 |
| P2-2 摄像头部署配置 | 未实施；`Scope/v2.md` §4，阶段 8 | `src/config.rs::AppConfig::fixed` 与测试 FakeCamera/FrameStore 提供当前固定部署；P0/P1 规约只要求固定参考摄像头 | 不阻塞，无隐式依赖 |
| P2-3 持久预览纹理 | 未实施；`Scope/v2.md` §4，阶段 9 | GUI preview/geometry 与 InspectionPresentation 使用 Frame/图元数据契约；功能测试不要求纹理跨帧持久化 | 不阻塞，无隐式依赖 |

## 7. 已知问题

### 阻塞

- 无。

### 非阻塞

- Reviewer B 指出 WU5 前既有的 `tests/edit_workflow.rs::formal_graph_completes_edit_validate_test_save_and_return_home` 第二次等待可能命中陈旧 Presentation；不影响 G5 证据，本阶段不修改。
- 工控机验收的数据来源仅为用户对 `a970bb5` 的完成且无异常确认；原始环境参数、逐项测量、资源曲线、定期采样和操作流水未导出。这是证据粒度限制，不改写为原始明细存在。

### 范围外

- P2-1～P2-3 未实施，计划归属阶段 8、9；上述审计未发现 P0/P1 隐式依赖。

## 8. WU0/DF-1 证据引用

WU0/DF-1 的机械修复、报告路径修正和完整门禁记录见 `docs/plan/v2/exec/07-regression-acceptance-log.md`；其结果不改变 GUI 行为，不使 `a970bb5` 工控机证据失效。

## 9. 阶段收口摘要

- P0-1～P1-5 已逐项映射到正式规约、实现和具名自动化/手工证据；阶段 7 §4～§6、§8、§9 清单已按对应证据收口。
- 唯一缺口 G2-1～G5-3 全部关闭；最终门禁通过：格式、Clippy、21 个测试目标 522 passed/0 failed（17 个非零目标）、synthetic 14/14、tuning 4/4、最大工作量 269.361 ms / 18,624,512 bytes、取消 11/11 / 0.152 ms、报告只读检查和 Nix 构建均通过，`result` 已删除。
- 工控机状态仅依据用户确认：`a970bb5` 已完成阶段 7 所需端到端、性能、取消、GUI 和 30 分钟运行且无异常；原始明细未导出。
- qualification 未在 WU6 执行；继续引用冻结报告的首次 2/4、唯一授权重试 4/4 和设备豁免历史，报告检查确认 `qualification_images_read=false qualification_executed=false`。
- P2-1～P2-3 属阶段 8/9 范围外，不阻塞 P0/P1 收口。
- 阻塞为无；§7 两项非阻塞事项如实保留。WU6 已通过监督者验收并以 `07262b1` 提交收口文档；最终 Reviewer PASS，无 blocker/major，阶段 7 可最终接受，v2 P0/P1 可发布。
