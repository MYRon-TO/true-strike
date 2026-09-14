# CP4 修复计划

## 决策与基线

- 当前分支 `fallback-5.4`，HEAD `bfaf691505f201f5a3e65ee1640b76731fa66e1f`；现有 WU5.4 未提交变更纳入本轮验收，保留，不回滚。`scripts/__pycache__/` 不纳入提交。
- 用户确认 MG-01～MG-05 与 `cargo test --all-features --lib gui::` 全部通过。此为用户回执，不是实施者实测；删除截图要求。
- F2 恢复中性错误类型与原算法错误的 1:1 分类，不修改算法或 GUI 基线诊断粒度。
- F3～F8 本轮修复；F9 保留公共 API，说明兼容用途与 kind 映射；F10 延期到 CP5/CP6，阶段 7 前确定跨 crate 公开面，本轮禁止扩大可见性。
- 单写者串行执行，不运行 GUI target、GUI 单元测试或真实设备测试。Worker 不提交；主执行者负责验收与提交。

## R1：架构门禁修复

状态：主执行者已验收。自测与 diff 检查通过；完整门禁仅报告 R2 已明确的六处 authoring ID 字面量。与 R2 串行，避免共享工作区并发写入。

目标：关闭 F3 门禁覆盖缺口、F4 失效例外和 F5 源码剥离漏检。

范围：`scripts/check_architecture.py` 及必要的门禁自测。排除 Rust 业务行为修改。

批准实现约束：正确区分生命周期与字符字面量；剥离 cfg(test) 字段时保留后续生产字段及 impl；保留注释、字符串、测试 item 的既有排除语义。移除 actor.rs→shape、driver_responses.rs→shape、result_views.rs→scheme 三条失效例外；保留真实承重例外。ID 字面量门禁覆盖 gui、application、authoring_adapters、bin 群组的生产代码。

验证：`python3 scripts/check_architecture.py --self-test`；`python3 scripts/check_architecture.py`；`git diff --check`。

验收：新增生命周期、字符字面量、cfg(test) 字段后生产依赖及各新增群组 ID 正反例；门禁可准确发现当前 authoring adapter 重复 ID。该 ID 失败是 R2 的明确前置债务，不为通过而增加例外。R1 与 R2 组成一致可验证提交批次。

## R2：行为保持与审查记录

状态：主执行者已验收。格式、Clippy、全目标构建、架构门禁及自测通过；非 GUI 库测试 379 项、registry 18 项、五个集成目标 11 项通过。新增 GUI 回归仅编译，用户回执仍对应修复前版本。

目标：修复 F2、F3 实现、F6～F8，完成 F1/F9/F10 文档处置。

范围：`src/adapters/authoring.rs`、`src/application/authoring.rs`、相关测试、`src/gui/update.rs`、`src/gui/update/update_extraction.rs`、`docs/core/Contract/Messages.md`、`docs/plan/v2_5_refactor/execution/{05_application,00_overview,09_manual_gui_checklist}.md`。

约束：算法错误到中性错误逐变体映射并固定测试；内置 ID 引用其 OPERATOR_ID 权威常量；ShuttingDown 使用既有 shutting_down_text；stage_operator_name 按传入 stage_id 查找该阶段实际 operator_id，不按 capability 取首项，找不到沿用已有缺失处理。保留公共 API，文档说明 AppCommand 和 modify_draft 的兼容保留及 ConfirmColorForInsert→ExtractColorTarget、EditDraft/CancelAuthoring→ModifyDraft 分类。WU5.3 零测试命令改为 builtin_operators::registry。仅删除截图要求，保留必要文字回执与失败日志要求。CP4 先标记修复待复审，不提前宣布通过。

验证：`cargo fmt --check`；`cargo clippy --all-targets --all-features -- -D warnings`；`cargo build --all-targets --all-features`；`python3 scripts/check_architecture.py` 与 `--self-test`；`cargo test --lib --all-features -- --skip gui::`；`cargo test --lib builtin_operators::registry -- --skip gui::`；`cargo test --test color_extraction_workflow --test edit_workflow --test edit_workflow_stage2 --test production_workflow --test shutdown_workflow --all-features`；`git diff --check`。

验收：以上验证通过且测试筛选非零；新增映射与错误分派/阶段定位回归覆盖（GUI 测试可编译但不得代运行）。用户回执如实记录为修复前版本证据，不冒充修复后重测。

## CP4-R：最终独立复审

状态：已通过。R1/R2 与 WU5.4 提交为 `c609091`。独立 Reviewer 结论 OK with notes；主执行者在该提交重新运行全部 R2 自动验证通过，接受本轮修复。

范围：错误映射与 GUI 诊断保持、门禁分词和生产源码保留、单一算子 ID、阶段身份定位、公共协议文档及用户回执；结合原 CP4 的 authoring token、单次 mutation、blocking service、catalog、presentation/GUI 边界检查必要的 WU5.4 集成风险。

验收：F2～F8 无未解决实质缺陷；F9 文档明确、F10 后续检查点有约束；无未解释的范围偏移。Reviewer 独立选择必要实现与测试，不代跑 GUI/设备测试。主执行者核实发现并裁决 CP4 状态。

## 最终验收

项目级自动验证全部通过：fmt、Clippy、全目标构建、架构检查及自测；非 GUI 库 379 项、registry 18 项、五个集成目标 11 项。修复提交 `c609091` 仅包含 WU5.4 与批准修复，未提交 scripts/__pycache__/，工作区无 progress.md。

主执行者裁决 CP4 通过，接受已有用户 GUI 回执为基线证据，修复后 GUI 回归留待 WU8.3，不宣称已重测。Reviewer 的颜色 Applying 失败恢复建议未证明可达，测试专用 Shape completion 副本存在覆盖风险，均作为阶段 8 非阻塞跟踪，不扩大本轮范围。F10 继续受 CP5/CP6 约束。
