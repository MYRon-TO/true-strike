# 阶段 7 步骤 1～6 阶段性验证记录

## 1. 验证范围与边界

本记录对应 `docs/plan/v1/exec/07-edit-workflow-execution.md` 的步骤 1～6，记录已实现部分与已取得证据。本记录不代表阶段 7 完成：步骤 7（GUI 领域表单纯逻辑）、步骤 8（GUI 命令、双观察协议与完整界面）和步骤 9（用户手工 GUI 验收与项目级门禁）尚未执行，GUI 手工证据未取得。

本步骤不处理 GUI 与真实摄像头验证。涉及窗口、文件对话框、编辑控件、预览和结果展示的验收全部留给步骤 9 用户手工测试，本阶段自动测试只使用替身、临时目录、临时文件和内存 Frame。

## 2. 已实现范围（步骤 1～6）

| 步骤 | 范围 | 交付物 |
| --- | --- | --- |
| 1 | Scheme Manager 编辑读取、草稿准备与保存事务 | `src/scheme/manager.rs`、`src/scheme/storage.rs`、`src/scheme.rs` 及对应单元测试 |
| 2 | EditMode、阶段 7 命令与完整编辑快照纯值 | `src/app_controller/state.rs`、`message.rs`、`snapshot.rs` 及对应测试 |
| 3 | 进入编辑模式与 ModifyDraft 原子提交 | `src/app_controller/actor.rs` 及对应测试 |
| 4 | ValidateDraft 与 SaveDraft 事务提交 | `src/app_controller/actor.rs` 及对应测试 |
| 5 | 测试检查、EditMode 事件过滤与 ReturnHome | `src/app_controller/actor.rs` 及对应测试 |
| 6 | 无 GUI 端到端集成测试 | `tests/edit_workflow.rs`、`tests/edit_workflow.rs` 内的正式组件图闭环 |

## 3. 关键实现结论

- Scheme Manager 提供无状态的 `load_for_edit`、`apply_mutation`、`validate_draft`、`build_test_plan` 和 `save_draft`；编辑读取不构建持久 Plan，保存事务在同目录排他临时文件完整写入后原子替换原文件，失败清理临时资源并保持原文件字节。
- AppState 增加封闭互斥的 `EditMode`，完整持有 ModeSessionId、配置路径、唯一权威草稿、`draft_version` 和可选 Presentation；EditMode 不持有生产 Plan、测试 Plan 或保存 Plan。
- `ModifyDraft` 严格按模式守卫、expected/actual 版本比较、单 mutation 候选、字段级校验、`checked_add` 递增、原子提交的顺序执行；版本冲突和字段级失败无部分提交。
- `ValidateDraft` 无副作用，只返回首个结构化 `ConfigInvalid` 或 `DraftValid`。
- `SaveDraft` 在文件副作用前检查 `revision + 1` 与 `draft_version + 1` 溢出；文件原子替换成功后才一次性提交新 revision 与新 draft_version；三个保存失败阶段稳定映射。
- `StartTestInspection` 按 InvalidMode → ConfigInvalid → NoFrame → Busy 顺序处理；测试 Plan 使用命令处理边界上的草稿构建，类型固定为 `InspectionKind::Test`，申请被拒绝时释放临时引用。
- Completed/Failed 事件按生命周期、模式与会话过滤，只更新当前匹配会话的 Presentation；TimedOut 不替换 Presentation；ReturnHome 先提交 Home 并释放草稿、路径和 Presentation，再无条件发送会话取消且不等待。
- 正式组件图（`start_application_with_camera_factory` + FakeCamera）下完成 启动 → Home → EnterEditMode（draft_version = 0）→ ModifyDraft → ValidateDraft → 发布 Frame → StartTestInspection → Test Presentation → SaveDraft → ReturnHome 闭环。

## 4. 验证命令与结果

实现过程中按步骤执行的定向命令全部通过，最终执行的项目级门禁如下：

| 命令 | 实际结果 |
| --- | --- |
| `cargo fmt --check` | 通过；退出码 0，无输出 |
| `cargo clippy --all-targets --all-features -- -D warnings` | 通过；退出码 0，无 warning |
| `cargo test --all-targets --all-features` | 通过；退出码 0。库测试 193 项、集成测试 23 项、example 参数测试 3 项，共 219 项通过，0 失败、0 忽略 |
| `git diff --check` | 通过；退出码 0，无输出 |

定向验证覆盖（实际执行并全部通过）：

- `cargo test --lib scheme::manager`、`scheme::codec`、`scheme::mutation`、`scheme::validation`、`scheme::plan`、`scheme::storage`
- `cargo test --lib app_controller::state`、`app_controller::message`、`app_controller::snapshot`
- `cargo test --lib app_controller::actor`（含 startup、commands、enter_edit、enter_production、scheme_wait、inspection、events、validate_draft、test_inspection、return_home）
- `cargo test --test edit_workflow`
- `cargo test --test production_workflow`

## 5. 提交记录

| 提交 | 内容 |
| --- | --- |
| `e537601 feat: add editable scheme persistence` | 步骤 1 |
| `d906d98 feat: define edit mode state and snapshots` | 步骤 2（含保持编译所需的 GUI 最小展示调整） |
| `923eb96 feat: complete edit draft controller workflow` | 步骤 3～5 的 App Controller 逻辑 |
| `d04af5b test: integrate edit workflow` | 步骤 5 的测试修正与步骤 6 集成测试 |

## 6. 偏差、阻塞项与残余风险

### 6.1 偏差

- 建议提交顺序为每步一个提交；实际将步骤 3～5 合并为一个功能提交，并将步骤 6 的测试修正并入集成测试提交。功能范围未扩大，提交内容与对应步骤一致。
- `docs/plan/v1/exec/07-edit-workflow-execution.md` 为用户提供且保持未跟踪的文件，未修改、未暂存、未纳入任何提交。
- 步骤 2 为保持 `cargo check --all-targets` 编译通过，在 `src/gui.rs` 增加了一个只读的 Edit 占位展示分支；该分支只显示草稿元数据，不构成步骤 7/8 的编辑表单或命令逻辑。

### 6.2 阻塞项

- 无自动验证阻塞项。
- 步骤 7、8 未实现，步骤 9 未执行。

### 6.3 残余风险

- 本记录未取得任何 GUI 手工证据。步骤 9 之前不得宣称阶段 7 的编辑界面、双观察协议、错误定位展示或结果区分通过验收。
- 保存失败三个阶段中，`Serialize`、`WriteTemporaryFile` 的自动证据已覆盖（`scheme::storage` 与 `scheme::manager` 测试）；`ReplaceOriginal` 的注入式失败路径未单独注入，依赖原子替换语义与现有测试，步骤 9 手工验收时不要求破坏文件系统。
- 窗口关闭仅记录为进程退出行为，与阶段 8 完整优雅关机无关。
