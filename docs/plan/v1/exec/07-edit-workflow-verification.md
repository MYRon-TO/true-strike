# 阶段 7：编辑模式闭环验证记录

## 1. 验证范围与结论

本记录对应 `docs/plan/v1/07-edit-workflow.md` 及执行计划步骤 1～9，合并了步骤 1～6 阶段性验证（原 `07-edit-workflow-steps-1-6-verification.md`）与步骤 7～9 验证。

步骤 1～6 的自动验证只使用替身、临时目录、临时文件和内存 Frame，不涉及 GUI 与真实摄像头；GUI 与摄像头证据由步骤 9 用户手工验收取得。

阶段 7 的编辑、校验、测试检查、原子保存、结构化判定规则编辑和 Return Home 闭环已实现；用户确认完整 GUI/摄像头清单通过；最终项目级门禁通过。本阶段未实现或验收阶段 8 的完整优雅关机，窗口关闭只表示进程退出。

## 2. 步骤 1～6 实现结果

### 2.1 已实现范围

| 步骤 | 范围 | 交付物 |
| --- | --- | --- |
| 1 | Scheme Manager 编辑读取、草稿准备与保存事务 | `src/scheme/manager.rs`、`src/scheme/storage.rs`、`src/scheme.rs` 及对应单元测试 |
| 2 | EditMode、阶段 7 命令与完整编辑快照纯值 | `src/app_controller/state.rs`、`message.rs`、`snapshot.rs` 及对应测试 |
| 3 | 进入编辑模式与 ModifyDraft 原子提交 | `src/app_controller/actor.rs` 及对应测试 |
| 4 | ValidateDraft 与 SaveDraft 事务提交 | `src/app_controller/actor.rs` 及对应测试 |
| 5 | 测试检查、EditMode 事件过滤与 ReturnHome | `src/app_controller/actor.rs` 及对应测试 |
| 6 | 无 GUI 端到端集成测试 | `tests/edit_workflow.rs` 内的正式组件图闭环 |

### 2.2 关键实现结论

- Scheme Manager 提供无状态的 `load_for_edit`、`apply_mutation`、`validate_draft`、`build_test_plan` 和 `save_draft`；编辑读取不构建持久 Plan，保存事务在同目录排他临时文件完整写入后原子替换原文件，失败清理临时资源并保持原文件字节。
- AppState 增加封闭互斥的 `EditMode`，持有 ModeSessionId、配置路径、唯一权威草稿、`draft_version` 和可选 Presentation；不持有生产 Plan、测试 Plan 或保存 Plan。
- `ModifyDraft` 按模式守卫、expected/actual 版本比较、单 mutation 候选、字段级校验、`checked_add` 递增、原子提交的顺序执行；版本冲突和字段级失败无部分提交。
- `ValidateDraft` 无副作用，只返回首个结构化 `ConfigInvalid` 或 `DraftValid`。
- `SaveDraft` 在文件副作用前检查 `revision + 1` 与 `draft_version + 1` 溢出；文件原子替换成功后才一次性提交新版本；三个保存失败阶段稳定映射。
- `StartTestInspection` 按 InvalidMode → ConfigInvalid → NoFrame → Busy 顺序处理；测试 Plan 在命令处理边界用草稿构建，类型固定为 `InspectionKind::Test`，申请被拒绝时释放临时引用。
- Completed/Failed 事件按生命周期、模式与会话过滤，只更新当前匹配会话的 Presentation；TimedOut 不替换 Presentation；ReturnHome 先提交 Home 并释放草稿、路径和 Presentation，再无条件发送会话取消且不等待。
- 正式组件图（`start_application_with_camera_factory` + FakeCamera）下完成 启动 → Home → EnterEditMode（draft_version = 0）→ ModifyDraft → ValidateDraft → 发布 Frame → StartTestInspection → Test Presentation → SaveDraft → ReturnHome 闭环。

## 3. 步骤 7、8 实现结果

### 3.1 编辑表单纯逻辑

- GUI 本地表单与 `DraftConfigSnapshot` 分离，不持有 App Controller 权威草稿。
- 名称、插入、删除、移动、启停、替换定义、替换参数和判定规则均构造单个 `DraftMutation`。
- StageId 使用确定性 `color_mean_match`、`color_mean_match_2` 等策略生成，并独立检查合法性和唯一性。
- `color_mean_match` 表单显式覆盖 ROI、target 和 tolerance 共 10 个 Float64 字段；空值、非有限值和解析错误不发送命令，不执行补全、裁剪或修正。
- `ConfigLocation` 按封闭类型映射到名称、阶段、参数或判定规则区域，不解析 diagnostic 决定控件。
- Presentation 按 `InspectionKind::Test` 或 `Production` 分类展示。

### 3.2 结构化判定规则编辑器

初次手工测试发现 Not、Compare 等复合节点只能使用固定子节点模板，不能继续编辑，未满足完整结构化编辑要求。修复后使用结构化前缀树：

- 任意选中节点可替换为 Literal、StageOutputRef、Not、And、Or 或 Compare；
- Not 固定一个可继续编辑的子节点；
- And/Or 支持 2～64 个有序子节点及结构化增删；
- Compare 固定左右子节点，并支持 Eq、Ne、Lt、Le、Gt、Ge；
- Literal 显式选择 Bool、Int64、Float64 或 String 并输入值；
- StageOutputRef 分别编辑 StageId 和 DecisionFieldId；
- 编辑器直接构造封闭 AST，不接受 JSON 文本或文本 DSL。

对应修复提交为 `d0f6074 fix: add structured decision expression editor`。

### 3.3 GUI 命令与观察协议

- Home 对同一候选路径提供 Enter Edit 和 Enter Production。
- Edit 页面显示路径、scheme_id、revision、name、draft_version、完整阶段、判定规则、状态、预览和 Test Presentation。
- ModifyDraft 使用独立 `ModifyObservation`；一般前台命令状态不替代双观察协议。
- 成功修改只有在可靠 `DraftModified(version)` 响应和 `observed_draft_version >= version` 同时成立后解除修改锁。
- 自动测试覆盖响应先到、快照先到和快照跳到更高版本；失败响应恢复当前已提交快照。
- 修改锁存在时不能发送第二次 mutation，也不能让 Validate、Test、Save 或 Return Home 越过当前命令；快照和预览仍继续刷新。
- Validate、Test 和 Save 的一次性结论来自可靠响应；`command_status` 只用于粗粒度展示。
- Return Home 成功后清除编辑表单、修改观察状态、候选路径、提示和 Presentation 图像缓存。

## 4. 用户手工 GUI 与摄像头证据

### 4.1 实际环境

用户在 `nix develop .` 环境中运行 `cargo run --bin true-strike`，于实际窗口和摄像头环境手工执行；未使用自动点击、截图识别、虚拟 compositor 或 GUI 自动化。

### 4.2 手工结果

用户确认下列完整清单全部通过：

1. Home 可选择有效配置，并分别进入 EditMode 和 ProductionMode。
2. Edit 页面正确显示路径、scheme_id、revision、name、draft_version、完整阶段和判定规则。
3. 可修改名称，插入、删除、移动、启停阶段，并替换阶段定义和参数。
4. `color_mean_match` 的 10 个 Float64 字段可编辑，非法本地输入不会提交 mutation。
5. 可编辑 AlwaysPass、AlwaysFail，以及 Literal、StageOutputRef、Not、And、Or、Compare 和六种比较操作符。
6. 修改命令在途时不能发送第二次修改，界面、状态和预览继续刷新且不冻结。
7. 字段级错误和完整校验错误显示对应结构区域及错误类别。
8. 未保存草稿可执行 Test 检查，结果明确标记为 Test，并显示关联检查 Frame。
9. 修改或保存不清除已有测试结果，新匹配结果到达后替换。
10. 保存成功后 revision 和 draft_version 更新；返回 Home 后重新进入可读取保存内容。
11. Return Home 后编辑表单、草稿信息、测试结果和本地提示被清除，旧结果不恢复。
12. Test/Production 的按钮和结果标签明确区分；预览持续更新，无明显积压或界面冻结。

初次测试唯一报告的问题是复合 Decision Rule 只能显示固定模板。修复为结构化前缀树后，用户再次确认受影响项目全部通过：Not(StageOutputRef)、嵌套 And/Or、Compare 左右节点、六种比较操作符、提交/校验/保存/重入后的结构一致性，以及非法字面量或空引用不发送修改。

无法安全人工制造的保存底层失败不要求破坏文件系统，使用 Scheme Manager、storage 和响应分类自动化证据。

## 5. 自动验证

### 5.1 定向验证

以下命令实际执行并通过：

```bash
cargo test --lib scheme::manager
cargo test --lib scheme::codec
cargo test --lib scheme::mutation
cargo test --lib scheme::validation
cargo test --lib scheme::plan
cargo test --lib scheme::storage
cargo test --lib app_controller::state
cargo test --lib app_controller::message
cargo test --lib app_controller::snapshot
cargo test --lib app_controller::actor
cargo test --test edit_workflow
cargo test --test production_workflow
cargo test --lib gui::form
cargo test --lib gui::expression
cargo test --lib gui::edit
cargo test --lib gui
cargo check --bin true-strike
cargo clippy --all-targets --all-features -- -D warnings
```

覆盖步骤 1～6（Scheme Manager、App Controller、集成测试）与步骤 7、8（GUI 纯逻辑，最终 GUI 定向测试 17 项通过、0 失败）。

### 5.2 项目级门禁

按执行计划在 Nix 开发环境中实际执行：

| 命令 | 最终结果 |
| --- | --- |
| `env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check` | 通过，退出码 0 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings` | 通过，退出码 0，无 warning |
| `env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features` | 通过；库测试 204 项、集成测试 23 项、example 参数测试 3 项，共 230 项通过，0 失败、0 忽略 |
| `env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features` | 通过，退出码 0 |
| `git diff --check` | 通过，退出码 0 |

首次全量测试中，既有 `camera::actor::tests::failures::close_failure_never_publishes_stopped_or_completes_stop` 出现一次时序失败：测试在预期 `CloseFailed` receipt 前收到通道关闭。该失败不涉及阶段 7 代码，未修改 Camera Actor 或其测试；定向复测 1/1 通过，之后重新执行完整测试 230/230 通过。该首次失败作为残余测试稳定性风险保留，不改写为从未发生。

## 6. 阶段完成标准核对

| 完成标准 | 证据与结论 |
| --- | --- |
| 用户可进入编辑模式并修改完整草稿 | 用户完整手工清单通过；全部 mutation 有 App Controller 和 GUI 纯逻辑证据 |
| draft_version 双观察协议正确 | 响应先到、快照先到、跳版和失败恢复自动测试通过；用户确认修改锁与界面刷新正常 |
| 未保存草稿可执行测试检查 | 正式组件图集成测试及用户手工 Test 结果通过 |
| 有效草稿可原子保存 | Scheme Manager/storage/App Controller 测试通过；用户确认 revision、draft_version 和重入内容一致 |
| GUI 仅硬编码 v1 唯一算子 | GUI 只包含 `color_mean_match` 固定 10 字段表单，未查询注册表描述符 |
| Expression 使用封闭结构化编辑器 | 结构化前缀树及路径编辑测试通过；用户修复后复测通过，无 JSON/DSL |
| Return Home 释放编辑资源并隔离旧结果 | App Controller、集成测试及用户手工清理结果通过 |
| 全项目质量门禁 | 最终格式、Clippy、测试、构建和 diff 检查全部通过 |

## 7. 提交记录

| 提交 | 内容 |
| --- | --- |
| `e537601 feat: add editable scheme persistence` | 步骤 1 |
| `d906d98 feat: define edit mode state and snapshots` | 步骤 2（含保持编译所需的 GUI 最小展示调整） |
| `923eb96 feat: complete edit draft controller workflow` | 步骤 3～5 的 App Controller 逻辑 |
| `d04af5b test: integrate edit workflow` | 步骤 5 的测试修正与步骤 6 集成测试 |
| `eb644ba feat: add edit form domain logic` | 步骤 7 GUI 表单、Expression 模型、错误定位和观察纯逻辑 |
| `babad31 feat: add edit workflow interface` | 步骤 8 GUI 命令、双观察状态和完整 Edit 页面 |
| `d0f6074 fix: add structured decision expression editor` | 手工验收发现的复合表达式编辑缺陷修复 |

步骤 9 本验证记录单独提交。

## 8. 偏差、阻塞项与残余风险

### 8.1 偏差

- 建议提交顺序为每步一个提交；实际将步骤 3～5 合并为一个功能提交，并将步骤 6 的测试修正并入集成测试提交。功能范围未扩大，提交内容与对应步骤一致。
- 步骤 2 为保持 `cargo check --all-targets` 编译通过，在 `src/gui.rs` 增加了一个只读的 Edit 占位展示分支；该分支只显示草稿元数据，不构成步骤 7/8 的编辑表单或命令逻辑。
- 步骤 7 的模块声明与纯逻辑文件作为同一提交，步骤 8 的 GUI 接入作为后续独立提交。
- 手工验收发现并修复复合 Expression 只能使用模板的问题；修复范围限于阶段 7 GUI 与纯逻辑。
- 首次项目级全量测试出现一次与阶段 7 无关的 Camera Actor 测试时序失败；未越界修改摄像头实现或测试，定向及最终全量复测通过。
- `docs/plan/v1/exec/07-edit-workflow-execution.md` 为用户提供且保持未跟踪的文件，未修改、未暂存、未纳入任何提交。

### 8.2 阻塞项

- 无自动验证阻塞项。
- 阶段 8 的完整优雅关机未实现，不属于本阶段验收范围。

### 8.3 残余风险

- 保存失败三个阶段中，`Serialize`、`WriteTemporaryFile` 的自动证据已覆盖；`ReplaceOriginal` 的注入式失败路径未单独注入，依赖原子替换语义与现有测试，手工验收未强制破坏文件系统。
- Camera Actor 测试存在一次实际时序失败记录，后续复测通过，仍是测试稳定性风险。
- 本阶段没有实现完整优雅关机；窗口关闭不得作为 `ShuttingDown → Terminated` 的证据。
- 工作树中的 `tests/fixtures/config/test_black_v1.json` 和 `test_black_v1-2.json` 为用户手工测试产生的未跟踪文件，未修改、未暂存、未纳入阶段提交。

## 9. 最终结论

阶段 7 的步骤 1～9 已完成。编辑模式、草稿版本协议、完整校验、未保存草稿测试检查、原子保存、结构化前缀树判定编辑、Test/Production 区分和 Return Home 闭环具备自动化及用户手工证据；最终项目级门禁通过。阶段 8 的严格优雅关机仍未实施或宣称完成。
