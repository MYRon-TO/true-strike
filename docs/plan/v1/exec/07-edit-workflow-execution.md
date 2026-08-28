# 阶段 7 执行计划：编辑模式闭环

## 1. 目标与范围

本计划用于执行 `docs/plan/v1/07-edit-workflow.md`。阶段目标是在阶段 6 的 Home/ProductionMode 闭环上增加 EditMode，完成“选择配置 → 进入编辑模式 → 修改草稿 → 完整校验 → 使用未保存草稿执行测试检查 → 原子保存 → 返回 Home”的闭环，并提供 v1 专用 iced 编辑界面。

阶段完成后，App Controller 必须继续作为 `ApplicationLifecycle`、`AppState` 和模式资源的唯一领域所有者。EditMode 必须唯一持有配置路径、权威可变 Draft Config、`draft_version` 和可选 Presentation；GUI 只能发送命令并读取完整不可变编辑快照，不得直接访问或修改权威草稿。

本阶段不得实现通用算子发现、描述符驱动表单、文本表达式 DSL、另存为、方案克隆、`scheme_id` 修改、配置热重载、外部文件修改检测、自动保存、保存重试、历史结果、多摄像头、摄像头恢复或阶段 8 的完整优雅关机协调。

GUI 和真实摄像头相关测试不得由 Worker 自动执行。涉及窗口、文件对话框、编辑控件、预览、按钮交互、结果视觉区分或目标摄像头时，Worker 必须停止，由主智能体联系用户手工测试。自动化测试只使用替身、临时目录、临时文件和内存 Frame；不得启动 GUI、调用文件对话框或访问 `/dev/video0`。

## 2. 规范依据

执行前必须阅读：

- `docs/README.md`
- `docs/core/Scope.md`
- `docs/core/Architecture.md`
- `docs/core/Contract.md`
- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/StateMachines.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/ExecutionAndCancellation.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/ConfigFileFormat.md`
- `docs/core/Contract/DecisionExpression.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Operators/ColorMeanMatch.md`
- `docs/plan/v1/README.md`
- `docs/plan/v1/07-edit-workflow.md`
- `docs/plan/v1/exec/06-production-workflow-execution.md`
- `docs/plan/v1/exec/06-production-workflow-verification.md`

规范优先级高于本计划。本计划只安排实现，不修改核心规约、阶段计划原文或既有验证记录。

## 3. 当前输入与已批准决策

### 3.1 已有交付物

- `src/scheme/model.rs` 已定义完整 `InspectionSchemeConfig`、全部 `DraftMutation`、`ParameterValue`、`DecisionRule` 和封闭 Expression AST。
- `src/scheme/mutation.rs` 已提供候选值式 `apply_draft_mutation`，覆盖全部 mutation 的字段级校验，并保持 `scheme_id`、`revision` 和目标 StageId 不变。
- `src/scheme/validation.rs` 已提供确定性完整校验和结构化 `ConfigLocation`、稳定错误码。
- `src/scheme/codec.rs` 已提供严格 Decode 和固定格式 Encode；Encode 当前同时执行完整校验。
- `src/scheme/plan.rs` 已提供完整校验后的不可变 `InspectionPlan` 构建。
- `src/scheme/manager.rs` 当前只提供生产配置的异步阻塞读取与 Plan 构建，尚无编辑读取、草稿操作和保存事务。
- `src/app_controller/` 已实现阶段 6 的 Home/ProductionMode、串行命令队列、可靠响应、快照发布、生产检查、事件过滤和 ReturnHome。
- `src/gui.rs` 已实现 Home/ProductionMode、文件对话框、预览和结果展示，当前只有一个通用 `command_in_flight` 标志，尚无草稿表单状态或 `draft_version` 双观察协议。
- `src/lifecycle.rs` 已完成正式组件组合，Scheme Manager、Latest Frame Reader、Inspection Actor 和 App Controller 边界可以直接扩展，不改变 GUI 的能力集合。
- 阶段 6 自动门禁已通过；GUI 手工证据仍有缺口。阶段 7 不得把阶段 6 未取得的手工证据改写为已通过。

### 3.2 模块边界

- `src/scheme/manager.rs`：无状态编辑读取、完整校验、测试 Plan 准备和保存事务；不得持有当前路径、当前草稿、当前 Plan 或 AppState。
- `src/scheme/storage.rs`：如保存实现需要拆分，集中临时文件创建、完整写入、关闭和原子替换；不包含 AppState 或版本提交。
- `src/app_controller/state.rs`：EditMode 领域状态及模式资源。
- `src/app_controller/message.rs`：阶段 7 命令、可靠响应和业务拒绝纯值。
- `src/app_controller/snapshot.rs`：完整 `DraftConfigSnapshot`、`EditScreenSnapshot` 和纯快照组合。
- `src/app_controller/actor.rs`：命令串行化、版本比较与提交、异步 Scheme Manager 完成消息、测试检查申请、事件过滤和 ReturnHome。
- `src/gui.rs`：允许拆为 `src/gui/` 子模块；只保存表单临时输入、命令观察状态和不可变最新快照，不保存权威草稿。
- `tests/edit_workflow.rs`：无 GUI、无真实摄像头的阶段 7 端到端闭环。

不得为了方便让 GUI 取得 `SchemeManager`、`OperatorRegistry`、`InspectionActorClient`、Camera Actor、Store Writer 或 Inspection Core。

### 3.3 Scheme Manager 决策

- Scheme Manager 继续只持有不可变 `Arc<OperatorRegistry>` 及无业务状态的文件能力。
- `load_for_edit(path)` 在独立阻塞执行环境中执行 Open → Read → strict Decode → complete Validate，成功返回拥有所有权的路径和配置，不构建 Plan。
- `apply_mutation(config, mutation)` 使用既有 `apply_draft_mutation` 形成完整候选值，只执行 mutation 规定的字段级校验。实现可以在独立阻塞执行环境中运行，但不得执行完整配置校验。
- `validate_draft(config)` 只执行完整静态校验；不构建 Plan，不写文件，不缓存结果。
- `build_test_plan(config)` 执行完整校验后实际构建不可变 Plan。完整校验后的构建失败直接 panic。
- `save_draft(path, config_with_new_revision)` 必须重新执行完整校验、实际构建 Plan、固定格式序列化、同目录唯一临时文件完整写入并关闭、原子替换原路径。返回成功只表示文件事务完成；内存 `revision` 和 `draft_version` 仍由 App Controller 在收到成功结果后提交。
- 保存用 Plan 只在保存操作内存活，成功或失败均不得返回给 App Controller 或进入 EditMode。
- Open、Read、Decode 保持 `ConfigLoadFailed` 分类；完整校验保持 `ConfigInvalid`；保存阶段只使用 `ConfigSaveFailed::{Serialize, WriteTemporaryFile, ReplaceOriginal}`。
- Serialize 表示固定格式完整字节生成失败；WriteTemporaryFile 包括同目录临时文件创建、完整写入、flush/关闭边界失败；ReplaceOriginal 表示原子替换失败。
- 临时文件名称必须在目标目录内唯一，创建必须使用排他创建。不得覆盖其他临时文件，不得在冲突或失败后隐式重试。
- WriteTemporaryFile 或 ReplaceOriginal 失败时清理本次临时资源。ReplaceOriginal 成功前不得修改原文件；不得执行备份回退、隐式重试、外部修改检测或合并。
- v1 不执行额外文件或目录 fsync。生产实现使用目标平台支持的同文件系统原子替换语义；若标准库或目标平台无法同时满足“关闭后替换、失败保持原文件、替换原子”三项，Worker 必须停止并报告，不得以先删除原文件、复制覆盖或双重 rename 冒充原子替换。
- 为稳定测试三个保存失败阶段，可以在 Scheme Manager 内部使用私有存储/序列化适配边界和测试替身。测试注入能力不得暴露给 GUI，也不得形成运行期恢复策略。

### 3.4 App Controller 状态、版本与提交决策

- `AppMode`、`AppState` 增加 EditMode；Home、EditMode、ProductionMode 保持封闭互斥。
- EditMode 完整持有 `ModeSessionId`、`PathBuf`、唯一权威 `InspectionSchemeConfig`、`draft_version: u64` 和可选不可变 Presentation，不持有生产 Plan、测试 Plan 或保存 Plan。
- 进入 EditMode 时，先在 Home 外完成读取与完整校验，再生成新 `ModeSessionId`，一次性提交 EditMode 和 `draft_version = 0`。
- `scheme_id` 在整个编辑会话只读；普通 mutation 不得改变 `scheme_id` 或 `revision`；只有 SaveDraft 成功后递增 `revision`。
- ModifyDraft 先检查生命周期和 EditMode，再比较 expected/actual version。版本冲突不调用 mutation，不改变草稿、版本、Presentation 或快照。
- 字段级校验成功后才检查并取得 `draft_version + 1`；候选草稿和新版本一次性提交。溢出直接 panic。
- ValidateDraft 读取命令处理时的当前草稿完整值，不提交任何领域变化。
- SaveDraft 在文件副作用前由 App Controller 使用 `checked_add` 同时取得新 revision 和新 draft_version；任一溢出直接 panic。Scheme Manager 只接收带新 revision 的待保存配置；文件替换成功后 App Controller 才一次性提交草稿 revision 与 draft_version。
- StartTestInspection 严格按 EditMode → 完整校验 → 构建临时 Plan → 固定当前 ModeSessionId → Store latest Frame → Actor submit 的顺序执行。因此业务错误顺序固定为 InvalidMode、ConfigInvalid、NoFrame、Busy。
- 测试申请使用 `InspectionKind::Test`。Accepted 后临时 Plan 只由申请/任务相关持有者继续持有；后续草稿修改或保存不影响在途任务。
- ModifyDraft、ValidateDraft、SaveDraft 和 StartTestInspection 均不清除已有 Presentation。只有当前会话匹配的 Completed/Failed 才替换 Presentation；TimedOut 不替换。
- ReturnHome 从 EditMode 离开时与 ProductionMode 使用相同边界：记录会话、提交 Home 并释放草稿/路径/Presentation，再无条件发送会话取消，不等待完成。

### 3.5 异步命令与快照决策

- 阶段 7 所有应用命令继续使用现有有界 FIFO 邮箱和独立 oneshot 响应；不得把命令结果放入 watch 快照。
- 当前命令等待 Scheme Manager 时，后续命令保持排队；App Controller 仍处理 InspectionEvent、Camera/Inspection 投影变化并发布携带同一 `Executing` 的快照。
- 每个 Scheme Manager 内部完成消息必须携带当前 `command_seq`。无当前命令、世代不匹配、重复完成或不相关错误类型直接 panic。
- `ForegroundOperation` 增加 EnteringEditMode、ModifyingDraft、ValidatingDraft、SavingDraft、StartingTestInspection。
- `DraftConfigSnapshot` 必须包含 draft_version、scheme_id、revision、name、完整 stages/parameters 和 decision_rule。快照使用拥有所有权的不可变值或 `Arc` 共享完整克隆，不得借用 EditMode，也不得形成可变别名。
- 成功 EnterEditMode、ModifyDraft 和 SaveDraft 时，必须从同一已提交 EditMode 状态生成编辑快照；随后发布 Idle，最后完成可靠响应。
- 最新值 watch 可以跳过目标版本。GUI 判断目标提交已观察时使用 `observed_draft_version >= response_version`，不得要求恰好相等。

### 3.6 GUI 决策

- Home 对同一候选路径提供 Enter Edit 和 Enter Production；文件选择状态继续只存在于 GUI 本地。
- 编辑屏幕显示路径、scheme_id、revision、name、draft_version、完整阶段列表、判定规则、Camera/Inspection/Command 状态、实时预览和最近测试结果。
- v1 只硬编码 `color_mean_match`。参数表单固定覆盖 ROI 的 x/y/width/height、target 的 h_deg/s/v、tolerance 的 h_deg/s/v，构造完整 `ParameterValue::Object` 和固定 `operator_id`。
- GUI 为 InsertStage 生成符合 `[a-z][a-z0-9_]{0,63}` 且在当前快照唯一的 StageId。生成策略必须是确定、可测试的本地策略；App Controller 仍独立校验。
- 阶段操作完整覆盖插入、删除、移动、启停、替换定义和替换参数。单次用户提交只能生成一个 DraftMutation。
- 判定规则编辑器必须使用封闭结构化模型，支持 AlwaysPass、AlwaysFail，以及 Literal、StageOutputRef、Not、And、Or、Compare 全部 Expression 节点和六个比较操作符；不得使用 JSON 文本框或文本 DSL 代替结构化编辑。
- GUI 本地表单输入与最新已提交 `DraftConfigSnapshot` 分离。收到新快照时，只在没有对应本地编辑冲突时重建表单；失败恢复必须以当前快照为依据，不得把失败候选写回快照。
- GUI 使用独立的 `ModifyDraft` 在途状态，不以阶段 6 的通用 `command_in_flight` 或 `command_status` 代替双观察协议。发送修改后立即禁止下一次草稿编辑，但继续接收和替换快照。
- ModifyDraft 成功响应和快照可以任意顺序到达。GUI 只有同时持有响应版本且当前编辑快照版本不低于该版本时才解除修改锁；失败响应到达后立即基于未改变的当前快照恢复。
- Validate、Save、StartTestInspection 和 ReturnHome 使用可靠响应更新一次性提示；命令状态只用于粗粒度展示。
- ConfigInvalid 必须按 `ConfigLocation` 结构定位字段或区域；`code` 用于稳定分类；`diagnostic` 只用于展示，不得解析诊断文本决定控件。
- 测试 Presentation 必须通过 `metadata.inspection_kind == Test` 明确显示为测试结果；生产结果继续显示为生产结果。Edit 页面不得发起生产检查，Production 页面不得发起测试检查。

### 3.7 自动测试边界

- Scheme Manager 测试使用临时目录、私有存储替身和固定配置，不修改用户文件。
- App Controller 测试使用可控 Scheme Manager 完成屏障、Latest Frame Store、Inspection client 替身或真实测试 Actor；不依赖 sleep、GUI 刷新概率或线程调度碰运气。
- 保存失败测试必须分别注入 Serialize、WriteTemporaryFile 和 ReplaceOriginal，并验证文件、revision、draft_version、Presentation 和快照均未部分提交。
- 快照/响应乱序测试使用显式消息顺序和 watch 观察屏障。不得通过随机调度重复运行来推断协议正确。
- GUI 自动测试只覆盖无窗口纯状态机和转换函数：表单到 mutation、StageId 生成、参数解析、ConfigLocation 定位、按钮可用性、修改双观察协议和结果分类。不得调用 `gui::run`、rfd、Wayland compositor 或真实摄像头。

## 4. 计划步骤

每个步骤由一个新的 Worker 执行。Worker 只能执行分配步骤，不得执行后续步骤、创建子智能体或提交代码。Worker 必须自行运行该步骤的验证命令，并报告变更文件、验证结果、偏差和阻塞项。主智能体轻量审查无偏差后，为该步骤单独提交。

### 步骤 1：实现 Scheme Manager 编辑读取、草稿准备和保存事务

**目标**

建立无业务状态、无截止、在独立执行环境中完成编辑读取、字段级候选、完整校验、测试 Plan 构建和原子保存的边界。

**文件范围**

- `src/scheme/manager.rs`
- `src/scheme/storage.rs`，仅在保存事务拆分需要时新增
- `src/scheme.rs`
- `src/runtime.rs`，仅限阻塞任务基础设施确需的最小调整
- `Cargo.toml`、`Cargo.lock`，仅在原子临时文件实现确需固定依赖时修改
- 对应 Scheme Manager、codec、mutation 和保存事务单元测试

**实现要求**

1. 增加编辑读取结果纯值，成功返回拥有所有权的路径和完整有效配置，不构建 Plan。
2. 复用既有严格读取错误分类，不接受 BOM、未知字段、重复字段、尾随内容、默认值或格式降级。
3. 提供无状态字段级 candidate、完整校验和测试 Plan 准备调用；不得缓存草稿、Plan 或校验结果。
4. 完整校验成功后的测试/保存 Plan 构建失败直接 panic。
5. 实现保存事务：带新 revision 的配置 → 完整校验 → 实际 Plan 构建 → 固定格式序列化 → 同目录排他临时文件 → 完整写入并关闭 → 原子替换。
6. 三个保存阶段错误稳定映射，且错误携带原配置路径；Plan 构建错误不得映射为保存业务错误。
7. 保存失败清理本次临时资源，原文件保持原字节；成功文件可由 strict decoder 重新读取并完整校验。
8. 输出字段顺序、两空格缩进、LF、末尾换行、Float64 表示和数组顺序符合 ConfigFileFormat。
9. 不执行 fsync、重试、备份、恢复、另存为、文件锁、外部修改检测或合并。
10. 测试覆盖有效编辑读取、字段级有效但完整无效的草稿、测试 Plan、有效保存、三个保存失败阶段、临时资源清理、固定字节形式及 Manager 不保留资源。

**验证**

```bash
cargo fmt --check
cargo test --lib scheme::manager
cargo test --lib scheme::codec
cargo test --lib scheme::mutation
cargo test --lib scheme::validation
cargo test --lib scheme::plan
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 编辑读取不构建持久 Plan；
- 字段级修改与完整校验边界未混合；
- 保存事务原子且失败不修改原文件；
- Scheme Manager 不持有当前编辑状态。

### 步骤 2：定义 EditMode、阶段 7 命令和完整编辑快照纯值

**目标**

建立 App Controller 阶段 7 状态机所需的封闭纯值类型和无副作用快照组合。

**文件范围**

- `src/app_controller/state.rs`
- `src/app_controller/message.rs`
- `src/app_controller/snapshot.rs`
- `src/app_controller.rs`
- `src/lib.rs`，仅限导出调整
- 对应纯值、所有权和组合测试

**实现要求**

1. 增加 EditMode 和 `AppMode::EditMode`，完整持有会话、路径、草稿、draft_version 和可选 Presentation。
2. 增加 EnterEditMode、ModifyDraft、ValidateDraft、SaveDraft、StartTestInspection 命令种类及各自可靠响应。
3. DraftVersionConflict 必须携带 expected/actual；ConfigSaveFailed 必须携带路径、phase、diagnostic。
4. 增加五个 ForegroundOperation 变体。
5. 增加 Screen::Edit、EditScreenSnapshot 和完整 DraftConfigSnapshot。
6. 快照完整携带 stages、parameters 和 decision_rule，不携带可变草稿借用、Plan、Registry、Actor client 或响应句柄。
7. `compose_snapshot` 同时支持 Home/Edit/Production，并按当前模式会话组合 InspectionStatus。
8. 测试覆盖模式互斥、Edit 展示完整性、draft_version = 0、快照独立存活、旧快照不提供可变别名、当前/旧会话检查状态矩阵。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::state
cargo test --lib app_controller::message
cargo test --lib app_controller::snapshot
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- EditMode 是 AppState 封闭变体且资源完整；
- 可靠响应与最新值快照分离；
- DraftConfigSnapshot 是完整、拥有所有权的不可变值；
- 快照组合无副作用。

### 步骤 3：实现进入编辑模式和 ModifyDraft 原子提交

**目标**

完成 Home → EditMode 状态外准备、完整初始快照发布，以及带版本守卫的单 mutation 提交。

**文件范围**

- `src/app_controller/actor.rs`
- `src/app_controller/message.rs`
- `src/app_controller/state.rs`
- `src/app_controller/snapshot.rs`
- `src/scheme/manager.rs`，仅限 App Controller 调用接口调整
- 对应 EnterEditMode、ModifyDraft、顺序和资源测试

**实现要求**

1. AppControllerClient 增加可靠 enter_edit_mode 和 modify_draft 方法。
2. EnterEditMode 先检查 lifecycle/Home；无效模式不读取文件。
3. Home 外异步执行读取和完整校验；等待期间保持 Home 和同一 Executing，后续命令不得越过。
4. 成功后生成新 ModeSessionId，一次性提交 EditMode、完整草稿、draft_version = 0、空 Presentation；发布 Edit 快照和 Idle 后响应。
5. 读取业务失败释放临时配置并保持 Home；内部完成消息世代不匹配直接 panic。
6. ModifyDraft 严格执行模式守卫 → expected/actual 比较 → 单 mutation candidate → 字段级校验 → checked_add → 原子提交。
7. 版本冲突不调用 Scheme Manager candidate；字段级失败不改变草稿、版本、Presentation 或快照。
8. 成功提交后从同一状态发布完整快照，再发布 Idle，最后响应 DraftModified(new_version)。
9. 全部 DraftMutation 变体必须通过 App Controller 命令边界测试；一次命令只能携带一个变体。
10. 测试证明 StageId 在移动、启停、定义替换和参数替换后不变；字段级成功但完整无效的草稿仍可继续修改。
11. 使用测试入口覆盖 draft_version 溢出 panic，禁止循环复用。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::actor::tests::enter_edit
cargo test --lib app_controller::actor::tests::modify_draft
cargo test --lib app_controller::snapshot
cargo test --lib scheme::mutation
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- EditMode 进入全有或全无；
- 初始完整快照版本为 0；
- 版本冲突和字段级失败无部分提交；
- 每次成功修改仅递增一次 draft_version。

### 步骤 4：实现 ValidateDraft 和 SaveDraft 事务提交

**目标**

完成完整草稿校验和“文件原子替换成功后才提交内存版本”的保存闭环。

**文件范围**

- `src/app_controller/actor.rs`
- `src/app_controller/message.rs`
- `src/app_controller/snapshot.rs`
- `src/scheme/manager.rs`、`src/scheme/storage.rs`，仅限调用边界修正
- 对应校验、保存、版本和资源测试

**实现要求**

1. AppControllerClient 增加 validate_draft 和 save_draft 可靠方法。
2. ValidateDraft 只在 EditMode 读取当前草稿执行完整校验；成功返回 DraftValid，失败返回首个 ConfigInvalid。
3. ValidateDraft 不构建 Plan，不改变草稿、版本、文件、Presentation 或快照内容。
4. SaveDraft 在任何文件副作用前检查 revision + 1 与 draft_version + 1；溢出直接 panic。
5. 使用新 revision 构造拥有所有权的待保存配置，异步调用 Scheme Manager；等待期间 EditMode 和 Executing 保持不变，后续命令排队。
6. ConfigInvalid、Serialize、WriteTemporaryFile、ReplaceOriginal 失败均保持原草稿、两个版本、Presentation 和已提交快照不变。
7. 原子替换成功后才一次性提交新 revision 与新 draft_version；从同一提交后状态发布完整快照、Idle，再完成 DraftSaved。
8. 保存用 Plan 不进入 EditMode；保存成功和失败均不清除 Presentation。
9. 测试验证磁盘、内存草稿和快照 revision 一致，draft_version 只成功递增一次，结果可严格重读，输出字节固定。
10. 使用 Arc/Weak 或测试探针证明保存 Plan 和待保存临时值不会被模式状态保留。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::actor::tests::validate_draft
cargo test --lib app_controller::actor::tests::save_draft
cargo test --lib scheme::manager
cargo test --lib scheme::codec
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- ValidateDraft 无副作用；
- 保存成功前实际构建 Plan；
- 文件替换成功前内存版本不提交；
- 任一业务失败不产生文件或内存部分提交。

### 步骤 5：实现测试检查、EditMode 事件过滤和 ReturnHome

**目标**

使用未保存草稿执行 Test 检查，并完成当前编辑会话结果更新和离开模式资源释放。

**文件范围**

- `src/app_controller/actor.rs`
- `src/app_controller/message.rs`
- `src/app_controller/state.rs`
- `src/app_controller/snapshot.rs`
- `src/scheme/manager.rs`，仅限测试 Plan 调用接口调整
- 对应测试检查、事件、ReturnHome 和资源测试

**实现要求**

1. AppControllerClient 增加 start_test_inspection。
2. 严格按 InvalidMode → ConfigInvalid → NoFrame → Busy 顺序处理；InvalidMode 不校验、不构建、不读 Store、不联系 Actor。
3. 完整校验后构建失败直接 panic；成功 Plan 使用命令处理边界上的完整草稿，类型固定为 Test。
4. 固定当前 ModeSessionId 后读取 Store 最新 Frame，再提交 Actor；NoFrame 不联系 Actor。
5. Accepted/Busy 只由 Actor 可靠响应决定；App Controller 不缓存 inspection_id，不以 projection 预判 Busy。
6. Busy 或 NoFrame 释放本次临时 Plan/Frame 引用；Accepted 后后续修改或保存不改变固定 Plan 和 Frame。
7. 当前 EditMode 会话匹配的 Completed/Failed 更新 Presentation；TimedOut 不替换；Home、Production 或会话不匹配事件整体丢弃。
8. Presentation metadata 必须保留 `InspectionKind::Test`；生产和测试结果不能混淆。
9. ReturnHome 同时支持 EditMode 和 ProductionMode：记录会话，提交 Home 并释放模式资源，随后无条件发送取消，不等待。
10. 修改、校验、保存、发起新测试均不清除旧 Presentation；只有新匹配 Completed/Failed 替换。
11. 测试覆盖未保存草稿参与检查、在途固定、全部错误顺序、迟到旧事件、事件/ReturnHome 两种顺序、旧任务 BusyWithPreviousSession 和资源释放。

**验证**

```bash
cargo fmt --check
cargo test --lib app_controller::actor::tests::test_inspection
cargo test --lib app_controller::actor::tests::events
cargo test --lib app_controller::actor::tests::return_home
cargo test --lib inspection::actor
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 未保存草稿可以执行 Test 检查；
- 错误顺序和资源释放符合规约；
- 当前 EditMode 只接受本会话事件；
- ReturnHome 释放编辑资源且旧事件不能恢复结果。

### 步骤 6：实现阶段 7 无 GUI 端到端集成测试

**目标**

在正式组件图和 FakeCamera 下验证编辑、测试、保存及模式隔离闭环。

**文件范围**

- `tests/edit_workflow.rs`
- `tests/support/`、`tests/fixtures/`，仅限阶段 7 通用替身和配置样例
- `src/lifecycle.rs`，仅限正式组合接口确需的最小调整
- 仅限修复集成测试暴露问题所需的阶段 7 源码

**实现要求**

1. 使用 `start_application_with_camera_factory` 或等价正式组件组合，不启动 iced。
2. 覆盖启动 → Home → EnterEditMode → 完整 version 0 快照 → ModifyDraft → ValidateDraft → 发布 Frame → StartTestInspection → Test Presentation → SaveDraft → ReturnHome。
3. 证明未保存修改参与 Test；检查接受后的后续修改/保存不改变固定 Plan 和 Frame。
4. 证明 SaveDraft 后磁盘 strict reread、EditMode 草稿和快照的 revision 一致。
5. 覆盖字段级成功但完整校验失败、修复后校验成功、NoFrame、Busy、ConfigInvalid、保存失败和旧事件过滤。
6. 覆盖 Edit → Home → Production 和 Production → Home → Edit 的资源与事件隔离；旧任务终止前新会话显示 BusyWithPreviousSession。
7. 每个测试显式停止或释放测试组件；测试清理不作为阶段 8 优雅关机证据。
8. 不调用 GUI、rfd、真实摄像头或用户文件。

**验证**

```bash
cargo fmt --check
cargo test --test edit_workflow
cargo test --test production_workflow
cargo test --lib app_controller
cargo test --lib scheme
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- 正式依赖图下无 GUI 编辑闭环通过；
- 测试与生产模式资源和结果隔离；
- 保存磁盘/内存/快照一致；
- 测试不依赖真实时间竞争或硬件。

### 步骤 7：实现编辑 GUI 领域表单与 mutation 构造纯逻辑

**目标**

建立 v1 专用 `color_mean_match`、阶段操作和结构化判定规则编辑逻辑，不启动窗口。

**文件范围**

- `src/gui.rs`，允许拆为 `src/gui/mod.rs`、`src/gui/edit.rs`、`src/gui/form.rs`、`src/gui/expression.rs`
- `src/lib.rs`，仅限模块导出调整
- 对应无窗口 GUI 纯逻辑测试

**实现要求**

1. 定义与 DraftConfigSnapshot 分离的 GUI 本地编辑表单状态。
2. 实现 name 修改和全部阶段操作到单个 DraftMutation 的构造。
3. 实现确定、唯一、合法的 StageId 生成，并测试空列表、冲突和后缀增长。
4. 硬编码 `color_mean_match` 的 10 个 Float64 字段；所有字段必须显式输入，禁止默认补全、裁剪或自动修正。
5. Float64 文本只在提交时转换为有限值并构造完整 ParameterValue；本地解析错误不发送命令。
6. 实现 AlwaysPass、AlwaysFail 和全部 Expression 节点的结构化编辑模型及 AST 构造，不使用 JSON/DSL 文本。
7. 实现 ConfigLocation 到 GUI 字段/区域的结构化定位纯函数，不解析 diagnostic。
8. 实现 Test/Production Presentation 展示分类纯函数。
9. 保持 GUI 模块不 import SchemeManager、Registry、Actor client、Inspection Core 或 Store Writer。
10. 自动测试只调用纯函数，不构造 iced window、Task 或文件对话框。

**验证**

```bash
cargo fmt --check
cargo test --lib gui::form
cargo test --lib gui::expression
cargo test --lib gui::edit
cargo check --bin true-strike
cargo clippy --all-targets --all-features -- -D warnings
```

如果实现保留单文件，Worker 必须报告等价测试名称和命令。

**完成条件**

- 每次表单提交只形成一个 DraftMutation；
- 唯一算子表单字段完整且不引入通用描述符系统；
- Expression 使用封闭结构化 AST；
- 错误定位依据 ConfigLocation 类型。

### 步骤 8：实现编辑 GUI 命令、双观察协议和完整界面

**目标**

将编辑表单连接到可靠命令和最新快照，完成无窗口可验证的 GUI 状态机；本步骤不执行窗口测试。

**文件范围**

- `src/gui.rs` 或 `src/gui/` 子模块
- `src/lifecycle.rs`，仅限 GUI 接入所需最小调整
- `src/main.rs`，仅限入口接入
- 对应无窗口 GUI 状态机测试

**实现要求**

1. Home 同一候选路径提供 Enter Edit 和 Enter Production，取消文件选择不发送命令。
2. Edit 页面展示完整草稿元数据、阶段、判定规则、预览、状态和 Test Presentation。
3. 提供 Modify、Validate、Test、Save、Return Home 操作；只通过 AppControllerClient 发送命令。
4. 将一般前台命令在途与 ModifyDraft 双观察状态分开；草稿修改锁不得阻塞快照刷新。
5. 实现响应先到/快照后到、快照先到/响应后到、快照跳至更高版本三种成功路径。
6. ModifyDraft 失败后使用当前未改变快照恢复；DraftVersionConflict 显示 expected/actual，并等待当前快照作为下一次操作依据。
7. 在修改锁解除前，所有会产生 DraftMutation 的控件不可再次提交；Validate、Save、Test 是否允许排队必须遵守统一前台命令在途策略，不得越过当前命令。
8. Validate、Save、Test 的一次性结果只使用可靠响应；command_status 不用于解除锁或宣称成功。
9. 成功 Save 后显示新 revision/draft_version；失败显示明确保存 phase。Presentation 不因修改、校验或保存清除。
10. Edit 与 Production 的检查按钮和结果标签明确区分 Test/Production。
11. ReturnHome 成功后清除编辑表单、修改观察状态、候选路径、提示和 Presentation 派生图像缓存；不得保留可再次提交的旧表单。
12. 继续使用替换式快照与单预览 Frame，不增加草稿快照历史或 Frame 队列。
13. 测试覆盖五个 GUI 观察顺序要求、第二次修改禁止、失败恢复、模式切换清理和按钮可用性。
14. 本步骤只执行编译和无窗口测试。需要观察窗口的事项全部留给步骤 9 用户手工验收。

**自动验证**

```bash
cargo fmt --check
cargo test --lib gui
cargo check --bin true-strike
cargo clippy --all-targets --all-features -- -D warnings
```

**完成条件**

- GUI 只依赖批准的命令、快照和 Latest Frame Reader；
- ModifyDraft 双观察协议在所有顺序下正确；
- 编辑界面覆盖阶段 7 全部用户操作；
- 未自动启动 GUI 或真实摄像头。

### 步骤 9：用户手工 GUI 验收、项目级门禁和验证记录

**目标**

由用户在目标 Wayland/摄像头环境完成编辑 GUI 手工验收，随后执行项目级自动门禁并记录实际证据。

**文件范围**

- `docs/plan/v1/exec/07-edit-workflow-verification.md`，在本步骤按实际结果新建
- 仅限修复阶段 7 验收问题所需的阶段 7 源码、测试或 GUI

**执行要求**

1. 主智能体必须先联系用户，请用户在目标环境运行：

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo run --bin true-strike
```

如果用户已位于正确的 Nix 开发 shell，可直接运行 `cargo run --bin true-strike`，但验证记录必须写明实际命令和环境。

2. 用户必须手工确认：
   - Home 可选择有效配置，并可分别进入 EditMode 和 ProductionMode；
   - Edit 页面正确显示路径、scheme_id、revision、name、draft_version、完整阶段和判定规则；
   - 可修改名称，插入/删除/移动/启停阶段，替换定义和参数；
   - `color_mean_match` 的 ROI、target、tolerance 全部 Float64 字段可编辑，非法本地输入不会发送修改；
   - 可选择 AlwaysPass、AlwaysFail，并可通过结构化控件构造 Literal、StageOutputRef、Not、And、Or、Compare；
   - 修改命令在途期间不能发送第二次修改，但快照、状态和界面保持刷新，界面不冻结；
   - 字段级错误和完整校验错误能定位到对应区域，ConfigInvalid 类别可理解；
   - 未保存草稿可执行测试检查，结果明确标记为 Test，并显示关联检查 Frame；
   - 修改或保存不清除已有测试结果，新匹配结果到达后替换；
   - 有效草稿保存后 revision 和 draft_version 更新，重新进入编辑模式可读取保存内容；
   - 可制造的 Serialize/WriteTemporaryFile/ReplaceOriginal 保存错误明确区分；无法安全人工制造的分支使用自动化证据，不要求破坏文件系统；
   - Return Home 后编辑表单、草稿信息、测试结果和本地提示被清除，旧结果不恢复；
   - Edit/Production 结果和按钮明确区分，持续预览无积压且界面不冻结。

3. GUI 手工测试由用户操作。Worker 和主智能体不得用自动点击、截图识别、虚拟 compositor 或替代 GUI 自动化宣称通过。
4. 用户应返回实际运行命令、逐项结果、失败现象和必要日志。证据不完整时不得把 GUI 验收标记为通过。
5. 如果发现问题，只允许修复阶段 7 范围内缺陷；不得实现阶段 8 关机、通用算子表单或其他非目标。
6. 修复后必须重新联系用户复测受影响 GUI 项，不能使用修复前结果覆盖复测。
7. 验证记录逐项对应 `07-edit-workflow.md` 的实施范围、测试要求、交付物和完成标准，只记录实际命令、实际结果、用户证据、偏差、阻塞项和残余风险。
8. 窗口关闭只记录为进程退出行为，不记录为阶段 8 优雅关机通过。

**自动验证**

```bash
env -u LD_LIBRARY_PATH nix develop --command cargo fmt --check
env -u LD_LIBRARY_PATH nix develop --command cargo clippy --all-targets --all-features -- -D warnings
env -u LD_LIBRARY_PATH nix develop --command cargo test --all-targets --all-features
env -u LD_LIBRARY_PATH nix develop --command cargo build --all-targets --all-features
git diff --check
```

如果当前环境无法执行 Nix，则直接运行同组 Cargo 命令，并在验证记录中写明原因。自动门禁不得替代 GUI 和真实摄像头手工验收。

**完成条件**

- 用户返回完整编辑 GUI/摄像头手工证据；
- 编辑、校验、测试、保存和 ReturnHome 端到端可用且界面不冻结；
- 全项目格式、Clippy、测试和构建通过；
- 验证记录只陈述实际证据；
- 未宣称完整优雅关机完成。

## 5. 子智能体执行规则

每次 Worker 调用必须只包含：

- 本计划文件路径；
- 唯一的步骤编号；
- 该步骤允许修改的文件；
- 该步骤验证命令；
- 禁止执行后续步骤、禁止创建子智能体、禁止提交。

Worker 必须使用 fresh context，并自行阅读本计划对应步骤及列出的相关规约。除非步骤明确允许，不得修改核心规约、其他阶段计划、既有验证记录或无关依赖。

Worker 遇到以下情况必须停止并联系主智能体：

- 规约与本计划已批准决策冲突；
- 需要新增未定义的 AppState、过渡状态、命令结果、默认值、重试、缓存或恢复策略；
- 无法保持 App Controller 为 lifecycle/AppState/模式资源唯一领域所有者；
- Scheme Manager 必须持有当前路径、草稿、Plan 或 AppState；
- 保存只能通过先删除原文件、非原子复制覆盖、备份回退或隐式重试实现；
- 保存实现无法在目标平台保持 ReplaceOriginal 失败时原文件不变；
- 后续命令必须越过当前未完成的 Scheme Manager 操作；
- 可靠响应只能通过 AppViewSnapshot 或 command_status 实现；
- ModifyDraft 必须携带多个 mutation，或版本失败后必须提交部分候选；
- GUI 必须直接访问可变 Draft Config、Registry、Scheme Manager、Actor、Core 或 Store Writer；
- GUI 必须通过解析 diagnostic、JSON 文本或 DSL 实现结构化编辑；
- GUI 必须建立草稿快照历史队列或允许第二个 ModifyDraft 在途；
- NoFrame 前必须联系 Inspection Actor，或 Busy 必须由 projection 预判；
- 测试 Plan 或保存 Plan 必须进入 EditMode；
- 修改、校验或保存必须清除 Presentation；
- 需要自动启动 GUI、自动点击、读取截图、使用虚拟 compositor 或访问真实摄像头完成 Worker 验证；
- 需要实现阶段 8 完整关机或其他范围外能力；
- 需要新增产品或架构决策。

## 6. 审查、返工与提交

1. 主智能体在每个步骤后检查变更文件、验证输出、计划偏差，以及版本提交、文件原子性、状态所有权、错误顺序、事件过滤和资源边界。
2. 无偏差且无设计缺陷时，立即为该步骤创建单独提交。
3. 有偏差或缺陷时，只允许同一 Worker 会话返工一次。
4. 一次返工后仍失败，停止阶段执行并向用户报告，不继续后续步骤。
5. 步骤提交不得包含用户预存改动或其他步骤内容。
6. 全部步骤完成后执行项目级质量门禁、审查完整 diff，并创建阶段收尾提交；若没有额外变更，不创建空提交。

建议提交顺序：

1. `feat: add editable scheme persistence`
2. `feat: define edit mode state and snapshots`
3. `feat: enter and modify edit drafts`
4. `feat: validate and save edit drafts`
5. `feat: run test inspections from drafts`
6. `test: integrate edit workflow`
7. `feat: add edit form domain logic`
8. `feat: add edit workflow interface`
9. `test: verify stage-seven edit workflow`

## 7. 最终验收

必须同时满足：

- Home、EditMode、ProductionMode 互斥，App Controller 是 lifecycle、AppState 和模式资源唯一所有者；
- EditMode 完整持有会话、路径、唯一权威草稿、draft_version 和可选 Presentation，不持有任何 Plan；
- 进入 EditMode 使用状态外准备，失败保留 Home，成功发布 version 0 的完整编辑快照后响应；
- DraftConfigSnapshot 完整、不可变、无 AppState 借用，旧快照不能修改当前草稿；
- ModifyDraft 携带 expected version 和单个 mutation，版本冲突或字段级失败无部分提交；
- 全部 DraftMutation 变体通过 App Controller 边界，StageId 的身份规则保持；
- GUI 同一时间最多一个 ModifyDraft 在途，响应与快照任意顺序及跳版时协议仍正确；
- ValidateDraft 返回首个结构化 ConfigInvalid，不构建 Plan 且无副作用；
- StartTestInspection 使用命令处理时未保存草稿构建临时不可变 Plan，严格遵守 InvalidMode、ConfigInvalid、NoFrame、Busy 顺序；
- 测试任务固定当前会话、Plan 和最新完整 Frame，后续修改或保存不改变任务输入；
- Test/Production metadata 和 GUI 展示明确区分；
- SaveDraft 在副作用前检查两个版本溢出，完整校验并实际构建 Plan；
- 保存使用同目录唯一临时文件和原子替换，三个保存失败阶段稳定可区分，失败保持原文件和内存版本不变；
- 保存成功后磁盘、内存草稿和编辑快照 revision 一致，draft_version 同步递增，固定格式可严格重读；
- 测试 Plan 和保存 Plan 不进入 EditMode，修改、校验、保存和发起新检查不清除 Presentation；
- Completed/Failed 只更新当前匹配会话，TimedOut 不替换 Presentation，旧事件不能污染后续模式；
- ReturnHome 先提交 Home 并释放草稿、路径和 Presentation，再按会话取消且不等待；
- GUI 只硬编码 `color_mean_match` 完整参数表单，不实现注册表查询或描述符驱动表单；
- Expression 使用封闭结构化编辑器，不实现文本 DSL；
- GUI 按 ConfigLocation 类型定位错误，不解析 diagnostic 决定控件；
- 用户已在目标 Wayland/摄像头环境完成编辑、校验、测试、保存、结果区分和 ReturnHome 手工验收；
- 阶段 7 未实现另存为、克隆、scheme_id 修改、热重载、外部修改合并、自动保存、重试、历史或完整优雅关机；
- `cargo fmt --check` 通过；
- `cargo clippy --all-targets --all-features -- -D warnings` 通过；
- `cargo test --all-targets --all-features` 通过；
- `cargo build --all-targets --all-features` 通过；
- `git diff --check` 通过。
