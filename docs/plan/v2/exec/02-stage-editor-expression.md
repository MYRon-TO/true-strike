# 阶段 2 执行计划：阶段编辑与表达式引用

## 1. 目的

本文件指导子智能体实施 [阶段 2：阶段编辑与表达式引用](../02-stage-editor-expression.md)。实施完成后，用户可以在 GUI 中修改阶段显示名称，并通过类型化选择控件建立 `StageOutputRef`，无需手写 `stage_id` 或 `field_id`。

本计划只覆盖阶段 2，不实现通用参数表单、阶段 ID 重命名、悬空引用自动修复、表达式语法扩展、颜色提取或轮廓能力。

## 2. 当前基线

计划编写时：

- 阶段 1 已完成，执行日志见 `01-contract-config-foundation-log.md`；
- 当前分支为 `v1`，工作区干净；
- `StageConfig.display_name`、`DraftMutation::SetStageDisplayName`、结构化 `ConfigLocation` 和草稿版本协议已经存在；
- GUI 目前只读显示阶段名称；
- `StageOutputRef` GUI 表单仍使用两个自由文本输入；
- 正式注册表目前只注册 `color_mean_match`；
- `OperatorDescriptor` 尚无用户显示名；
- `StartedApplication` 尚未向 GUI 提供只读算子编辑目录。

正式执行前必须重新确认基线，不得把本节当作实时状态。

## 3. 已批准的稳定决策

### 3.1 算子用户显示名

`OperatorDescriptor` 增加稳定的 `editor_display_name: String`：

- 长度为 1～128 个 Unicode 标量值；
- 不得包含 Unicode 控制字符；
- 允许不同算子使用相同显示名；
- 不参与 OperatorId、构建、执行、校验或结果关联；
- 正式 `color_mean_match` 的显示名固定为 `ROI 颜色均值匹配`；
- 注册表初始化校验失败属于初始化契约错误，直接 `panic`。

不得从 `operator_id` 临时格式化、翻译或猜测用户显示名。

### 3.2 `OperatorEditorCatalog`

新增独立只读模型：

```text
OperatorEditorCatalog
└── entries: OperatorEditorEntry[]
    ├── operator_id: OperatorId
    ├── display_name: String
    └── decision_fields: OperatorEditorDecisionField[]
        ├── field_id: DecisionFieldId
        └── value_type: ExpressionType
```

约束：

- 只能从已经验证且不可变的 `OperatorRegistry` 纯构造；
- 算子顺序保持注册表声明顺序；
- 字段顺序保持 `OutputContract.decision_fields` 声明顺序；
- 对外只提供不可变查询，不提供增删改接口；
- 不复制或暴露参数模式、Builder、ExecutableOperator、BuildContract、取消对象、Artifact Provider 或注册表引用；
- 目录条目必须与同源注册表的 OperatorId、字段 ID 和字段类型完全一致；
- 构造时发现不一致直接 `panic`，GUI 不执行修补或回退映射。

应用启动时从同一个 `Arc<OperatorRegistry>` 构造 `Arc<OperatorEditorCatalog>`：

- `SchemeManager` 继续持有注册表；
- `StartedApplication` 向 GUI 提供只读目录；
- 目录不进入 `AppViewSnapshot`，避免在每次快照中重复复制；
- GUI 不取得注册表或任何执行能力。

### 3.3 引用候选与错误

新增纯逻辑候选模型：

```text
ReferenceCandidate
├── stage_id: StageId
├── stage_display_name: String
├── operator_id: OperatorId
├── field_id: DecisionFieldId
└── value_type: ExpressionType
```

候选生成规则：

- 输入仅为当前 `DraftConfigSnapshot` 的阶段值和 `OperatorEditorCatalog`；
- 只为已启用阶段生成候选；
- 不应用阶段前向引用限制；
- 保持配置阶段顺序和目录字段顺序；
- 不读取实际 StageOutput，不执行算子，不调用完整配置校验；
- 同名阶段始终在展示文本中同时包含 StageId；
- 草稿阶段的 OperatorId 在目录中不存在时返回显式 `ReferenceCandidateError`，不得静默跳过；
- 空候选必须区分：没有启用阶段、启用阶段没有判定字段、没有兼容类型字段、目录与草稿不一致。

### 3.4 上下文类型约束

使用封闭类型约束：

```text
CandidateTypeConstraint
├── Any
├── Exact(ExpressionType)
└── Numeric
```

根据选中表达式路径计算约束：

- 表达式根节点期望 `Bool`；
- `Not`、`And`、`Or` 的子节点期望 `Bool`；
- `Lt`、`Le`、`Gt`、`Ge` 的任一侧基础约束为 `Numeric`；
- `Eq`、`Ne` 在另一侧类型可由局部结构确定时使用相同的 `Exact` 类型，否则为 `Any`；
- 顺序比较另一侧已知为 `Int64` 或 `Float64` 时，使用对应 `Exact` 类型；
- 顺序比较另一侧已知为 `Bool` 或 `String` 时没有兼容候选，并给出明确原因；
- 局部已知类型包括字面量、逻辑/比较节点的固定 Bool 结果，以及能由当前目录和草稿解析的已有引用；
- 已有引用失效或局部结构不足时不得猜测，退回父节点能够确定的最宽约束；
- 不执行 `Int64`/`Float64` 或其他隐式转换；
- GUI 过滤只改善编辑体验，不改变 Scheme Manager 的完整校验权威。

### 3.5 `StageOutputRef` 本地表单

GUI 表单不再保存自由文本引用，改为：

```text
StageOutputRefForm
├── stage_id: Optional<StageId>
└── field_id: Optional<DecisionFieldId>
```

规则：

- 从权威 AST 建立表单时保留原始类型化 StageId 和 DecisionFieldId，即使引用当前失效；
- 新建引用节点时两个值均为未选择，不生成空字符串标识；
- 选择阶段时直接保存选项携带的 StageId，并将字段重置为未选择；
- 选择字段时直接保存选项携带的 DecisionFieldId，不解析展示文本；
- 构造 `SetDecisionRule` 前，未选择状态作为本地表单错误处理；
- 不自动选择第一个阶段或字段；
- 只有用户选择新候选后才替换已有失效引用。

失效状态使用封闭分类：

```text
ReferenceStatus
├── Valid
├── StageUnselected
├── FieldUnselected
├── StageMissing
├── StageDisabled
├── FieldMissing
└── CatalogInconsistent
```

GUI 对 `StageMissing`、`StageDisabled` 和 `FieldMissing` 使用明确中文提示，并继续显示原 StageId 和 FieldId。

### 3.6 阶段名称编辑状态

- `EditFormState` 中的 `display_name` 是 GUI 本地输入副本；权威值始终来自最新 `DraftConfigSnapshot`；
- 提交只构造一个 `SetStageDisplayName`；
- 名称修改与其他草稿修改共用单次 `ModifyDraft` 在途锁定及响应/快照协调；
- 成功后等待可靠响应和目标或更高版本快照，再标记未保存；
- 失败时从当前权威快照重建本地表单；
- `StageLocation::DisplayName` 映射到独立 `StageErrorArea::DisplayName`，错误显示在对应名称控件附近；
- 版本冲突、`ConfigInvalid` 和模式错误不自动重试；
- 返回主页、模式变化和关机清除名称输入错误、引用选择和表达式本地状态。

## 4. 通用执行规则

每个步骤由一个新的 Worker 执行。Worker 只能读取本计划、当前步骤指定的文件和完成该步骤所必需的直接依赖，不得执行后续步骤或创建子智能体。

每个 Worker 必须：

1. 只实施当前步骤；
2. 补充或更新当前步骤要求的测试；
3. 运行当前步骤规定的验证命令；
4. 报告修改文件、验证结果、偏差和阻塞；
5. 遇到未批准的接口选择、范围扩张或规约冲突时停止并联系监督者；
6. 不提交代码，由监督者轻量复核后提交；
7. 不修改或提交执行开始前已经存在的无关工作区改动。

监督者在每步完成后进行轻量复核。无偏差时单独提交该步骤；出现偏差时只允许同一 Worker 修正一次，第二次仍失败则停止执行并联系用户。

执行日志不得写入本文件。实施时新建 `docs/plan/v2/exec/02-stage-editor-expression-log.md`，只记录基线、步骤状态、提交号、验证结果、GUI 手工测试结果和遗留问题。

## 5. 基线确认

正式执行步骤 1 前，由监督者执行：

```bash
git status --short
cargo test --all-targets --all-features
```

要求：

- 记录现有未提交文件，后续提交不得误纳入；
- 基线测试失败时停止，不得把既有失败混入阶段 2 修改；
- 确认阶段 1 日志状态为完成；
- 不要求为基线确认创建提交。

## 6. 分步实施

### 步骤 1：固定阶段 2 正式规约

**目标**：先固定算子编辑元数据、目录、候选、类型过滤、失效引用和 GUI 提交边界。

**主要文件**：

- `docs/core/Contract/OperatorDescriptor.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Contract/DecisionExpression.md`
- `docs/core/Contract/Messages.md`
- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/SystemInvariants.md`
- `docs/core/Architecture.md`
- `docs/core/Operators/ColorMeanMatch.md`
- `docs/README.md`

**实施内容**：

1. 在 `OperatorDescriptor` 中加入第 3.1 节定义的 `editor_display_name` 和初始化校验规则。
2. 定义 `OperatorEditorCatalog` 的封闭只读结构、纯构造、顺序、不一致处理和禁止复制能力清单。
3. 明确目录作为应用启动后的独立只读 GUI 依赖，不进入 AppViewSnapshot。
4. 固定 `ReferenceCandidate`、空候选原因、候选错误和稳定顺序。
5. 固定第 3.4 节的局部类型约束，不改变表达式语法和 Scheme Manager 静态类型规则。
6. 固定类型化选择、未选择状态、切换阶段重置字段和禁止解析展示文本。
7. 固定失效引用保留及 `StageMissing`、`StageDisabled`、`FieldMissing` 展示规则。
8. 补齐阶段名称输入、单 mutation、失败恢复、字段定位和响应/快照乱序协调。
9. 增补系统不变量：GUI 不持有执行能力；过滤不替代完整校验；失效引用不自动修复。
10. 更新 `color_mean_match` 正式显示名和文档索引说明。

**禁止事项**：

- 不把目录放入配置文件；
- 不把目录变成可变注册表副本；
- 不扩展 Expression AST；
- 不定义通用参数表单；
- 不改变 App Controller 的草稿提交权威。

**验证**：

```bash
git diff --check
```

人工交叉检查 `OperatorDescriptor.md`、`SchemeAndOperators.md`、`Messages.md` 和 `Architecture.md` 中的目录所有权及 GUI 能力边界一致。

**完成标准**：正式规约可以独立回答目录来源、展示名、候选顺序、过滤规则、失效引用和名称提交协议。

---

### 步骤 2：实现描述符元数据和只读编辑目录

**目标**：建立不含执行能力的目录纯逻辑。

**主要文件**：

- `src/scheme/registry.rs`
- `src/scheme/registry/validation.rs`
- `src/scheme/operators/color_mean_match.rs`
- `src/scheme/registry_tests.rs`
- 新建 `src/scheme/editor_catalog.rs`
- `src/scheme.rs`

**实施内容**：

1. 为 `OperatorDescriptor` 增加 `editor_display_name`。
2. 按第 3.1 节校验显示名；非法值在注册表初始化时 panic。
3. 为正式颜色算子设置固定显示名。
4. 实现私有存储、只读访问器和 `from_registry` 纯构造。
5. 目录只复制 OperatorId、显示名、DecisionFieldId 和 ExpressionType。
6. 保持注册表与字段声明顺序，不排序、不去重、不格式化 ID。
7. 不向目录类型加入 Builder、trait object、参数模式、执行或取消字段。

**测试要求**：

- 合法目录与正式注册表的 OperatorId、字段 ID、字段类型和顺序完全一致；
- 多算子、多字段顺序稳定；
- 空注册表产生空目录；
- 空显示名、超长显示名和控制字符触发初始化失败；
- 重复算子、重复字段和类型不一致继续由注册表初始化拒绝；
- 通过类型字段和公开 API 检查目录没有执行入口。

**验证**：

```bash
cargo test scheme::registry
cargo test scheme::editor_catalog
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：目录可由任意已验证注册表确定性构造，且无法通过其公开 API 构建或执行算子。

---

### 步骤 3：接入应用启动和 GUI 只读依赖

**目标**：让 GUI 使用与 Scheme Manager 同源的目录，但不取得注册表。

**主要文件**：

- `src/lifecycle.rs`
- `src/gui.rs`
- 必要的生命周期和 GUI 测试

**实施内容**：

1. 应用启动时先构造唯一正式注册表，再从该注册表构造目录。
2. `SchemeManager` 持有注册表；`StartedApplication` 只向 GUI 增加 `Arc<OperatorEditorCatalog>`。
3. `GuiRuntime` 持有目录共享引用。
4. 不向 `AppControllerClient`、`AppViewSnapshot` 或 Latest Frame Store 增加目录字段。
5. 保持现有启动、关机和资源释放顺序。

**测试要求**：

- GUI 启动结果包含正式颜色算子目录；
- 目录和 Scheme Manager 使用同源注册表构造路径；
- AppViewSnapshot 结构不增加目录或注册表；
- GUI 获得的类型不提供 OperatorRegistry 或执行对象；
- 关机不等待 GUI 释放目录共享引用。

**验证**：

```bash
cargo test lifecycle
cargo test gui
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：GUI 启动后可读取目录，既有组件职责和快照替换语义不变。

---

### 步骤 4：实现引用候选和失效状态纯逻辑

**目标**：独立完成候选生成和已有引用状态分类，不接入 GUI 控件。

**主要文件**：

- 新建 `src/gui/reference_candidates.rs`
- `src/gui.rs`
- 必要的测试辅助代码

**实施内容**：

1. 实现 `ReferenceCandidate`、`ReferenceCandidateError`、空候选原因和 `ReferenceStatus`。
2. 从完整阶段快照和目录生成候选。
3. 只包含启用阶段，允许引用后置启用阶段。
4. 保持阶段和字段声明顺序。
5. 使用类型化 ID；展示标签始终包含 `display_name` 和 `stage_id`。
6. 实现已有引用状态解析，失效时保留原 ID。
7. 未注册算子或目录不一致返回显式错误，不跳过、不选择替代字段。
8. 不调用 `validate_config`、不构建 Plan、不读取 StageOutput。

**测试要求**：

- 启用阶段进入候选，禁用阶段不进入；
- DecisionRule 可引用配置中后置启用阶段；
- 同名 display_name 仍按 StageId 区分；
- 多阶段、多字段顺序稳定；
- 无阶段、无启用阶段、无判定字段和目录不一致分类明确；
- 阶段删除、禁用和算子替换分别得到规定状态；
- 失效引用原 StageId、FieldId 不变；
- 不自动选择首项。

**验证**：

```bash
cargo test gui::reference_candidates
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：候选和失效分类为确定性纯逻辑，错误不会被静默吞掉。

---

### 步骤 5：实现局部期望类型和候选过滤

**目标**：独立完成表达式上下文类型过滤，避免与 GUI 控件混写。

**主要文件**：

- `src/gui/expression.rs`
- `src/gui/reference_candidates.rs`
- 对应模块单元测试

**实施内容**：

1. 实现 `CandidateTypeConstraint` 和选中路径约束计算。
2. 实现不执行完整校验的局部已知类型推断。
3. 覆盖根节点、逻辑节点、相等比较和顺序比较规则。
4. 使用当前候选查找解析已有有效引用类型；失效引用类型视为未知。
5. 过滤结果保持原候选顺序。
6. 为“没有兼容字段”和“表达式上下文本身已明显冲突”提供不同原因。
7. 不执行任何隐式转换。

**测试要求**：

- 根、Not、And、Or 只提供 Bool；
- Eq/Ne 的另一侧 Bool、Int64、Float64、String 分别精确过滤；
- Lt/Le/Gt/Ge 只提供 Int64 或 Float64；
- 已知数值侧使另一侧精确到相同数值类型；
- 顺序比较已知 Bool/String 时没有候选且原因明确；
- 未知局部类型时使用最宽合法约束；
- 有效引用可提供已知类型，失效引用不被猜测；
- Int64 与 Float64 不互相兼容；
- 过滤不改变候选顺序。

**验证**：

```bash
cargo test gui::expression
cargo test gui::reference_candidates
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：所有阶段文件列出的类型过滤规则都有独立纯逻辑测试。

---

### 步骤 6：实现阶段名称 GUI 提交闭环

**目标**：在不改表达式控件的前提下完成名称编辑和字段错误定位。

**主要文件**：

- `src/gui.rs`
- `src/gui/edit.rs`
- `src/gui/edit_views.rs`
- `src/gui/update.rs`
- `src/gui/refresh.rs`
- `src/gui/texts.rs`
- `src/gui_tests.rs` 或对应模块测试
- `tests/edit_workflow.rs`

**实施内容**：

1. 当前阶段参数区增加显示名称输入和提交按钮。
2. 增加名称输入消息和提交消息。
3. `EditFormState` 提供只构造 `SetStageDisplayName` 的方法。
4. 名称提交复用既有 `SubmitMutation` 和 `ModifyObservation`，不得建立第二套请求协议。
5. 增加 `StageErrorArea::DisplayName` 和 GUI 本地错误目标状态。
6. `ConfigInvalid(StageLocation::DisplayName)` 在名称控件附近展示；diagnostic 仍不作为分支依据。
7. 提交失败时从当前权威快照恢复名称；成功时等待响应及目标或更高版本快照。
8. 输入、成功提交、重新选择会话、返回主页和关机时按批准规则清除错误状态。
9. 不改变 StageId、阶段选择、ROI 选择或表达式引用。

**自动化测试要求**：

- 输入只改变本地副本；
- 提交只产生一个 `SetStageDisplayName`；
- 成功只修改名称并进入未保存状态；
- 响应先到、快照先到和跳过目标版本均完成协调；
- 空、超长和控制字符名称失败后恢复权威值并定位 DisplayName；
- 版本冲突和 ConfigInvalid 不自动重试；
- 名称重复仍可提交；
- StageId 和已有表达式引用保持不变；
- 返回主页、模式变化和关机清除本地名称状态。

**验证**：

```bash
cargo test gui::edit
cargo test gui
cargo test --test edit_workflow
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：名称编辑完整复用 App Controller 单 mutation 协议，失败恢复和字段定位可自动验证。

---

### 步骤 7：迁移 `StageOutputRef` 本地表单和类型化消息

**目标**：移除引用自由文本状态，为下拉控件建立可测试的类型化更新逻辑。

**主要文件**：

- `src/gui/expression.rs`
- `src/gui.rs`
- `src/gui/update.rs`
- `src/gui/refresh.rs`
- 对应单元测试

**实施内容**：

1. 将 `ExpressionNodeForm::StageOutputRef` 改为第 3.5 节的 Optional 类型化 ID。
2. 权威 AST 转表单时完整保留有效或失效引用 ID。
3. 新建引用节点使用明确未选择状态。
4. 增加类型化阶段选择和字段选择消息，删除自由文本编辑消息。
5. 选择阶段时清空字段；选择字段时只接受当前阶段和类型约束下的候选。
6. `build()` 对未选择状态返回本地表单错误，不构造空字符串 ID。
7. 继续只在用户点击“修改判定规则”时构造一次 `SetDecisionRule`。
8. 快照刷新、返回主页、模式变化和关机清除过期选择路径及本地引用状态。

**测试要求**：

- AST 往返保持 StageId 和 FieldId；
- 新引用节点不会生成空字符串；
- 阶段选择直接使用 StageId，并清除旧字段；
- 字段选择直接使用 DecisionFieldId；
- 失效引用往返不被自动修复；
- 未选择状态无法提交；
- 展示文本变化不影响类型化值；
- 单次表达式提交只产生一个 SetDecisionRule；
- 旧自由文本消息和解析路径已删除。

**验证**：

```bash
cargo test gui::expression
cargo test gui
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：引用编辑状态不再依赖字符串标识输入或展示文本反解析。

---

### 步骤 8：接入表达式引用下拉和失效展示

**目标**：完成 StageOutputRef GUI 交互和明确空状态展示。

**主要文件**：

- `src/gui/edit_views.rs`
- `src/gui/update.rs`
- `src/gui.rs`
- `src/gui/reference_candidates.rs`
- `src/gui_tests.rs` 及必要模块测试

**实施内容**：

1. `decision_rule_view` 和选中节点编辑器取得当前阶段快照、目录和候选过滤结果。
2. 使用 iced 类型化选择控件替换 `stage_id` 和 `field_id` 文本输入。
3. 阶段选项显示 `display_name`、StageId 和必要的算子信息；选项值直接携带 StageId。
4. 字段选项只显示所选阶段公开且类型兼容的字段；选项值直接携带 DecisionFieldId。
5. 显示字段类型，避免相同字段标签产生误解。
6. 当前引用失效时显示原 StageId、FieldId 和明确失效原因，选择控件不自动选首项。
7. 无候选时显示第 3.3 节定义的具体原因。
8. 目录不一致时只显示契约错误，不猜测字段、不回退自由文本。
9. 保持整个表达式只在最终提交时发送一次 SetDecisionRule。

**自动化测试要求**：

- GUI 选项模型保留顺序和类型化 ID；
- 同名阶段标签包含不同 StageId；
- 切换阶段后旧字段进入未选择状态；
- Bool、Int64、Float64、String 过滤结果正确；
- 没有启用阶段、没有字段和没有兼容字段提示不同；
- 阶段删除、禁用和字段不存在提示正确；
- 失效引用原值保留，且不自动选择首项；
- 正常 StageOutputRef 流程不存在自由文本输入。

**自动验证**：

```bash
cargo test gui::reference_candidates
cargo test gui::expression
cargo test gui
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**GUI 手工测试门禁**：

自动验证通过后，Worker 停止并向监督者提交手工测试清单。监督者必须联系用户执行以下测试，在用户反馈结果前不得将本步骤标记完成：

1. 进入编辑模式，选择阶段后修改显示名称并提交；阶段列表和当前阶段区更新，界面标记为未保存；
2. 输入空名称或控制字符，确认错误定位到名称控件且输入恢复为权威名称；
3. 使用两个重复 `display_name`、不同 StageId 的阶段，确认列表和引用阶段下拉可区分；
4. 新建 StageOutputRef，确认只能通过阶段和字段下拉选择，界面没有 `stage_id`/`field_id` 自由文本框；
5. 在 Bool 逻辑位置只看到 Bool 字段；在数值顺序比较位置只看到 Int64/Float64，并确认已知一侧类型会进一步精确过滤；
6. 修改为引用后置启用阶段并提交，确认可通过完整校验；
7. 先建立有效引用，再禁用被引用阶段，确认原 StageId/FieldId 保留并显示“阶段已禁用”，且不会自动改选其他字段；
8. 重新启用后删除被引用阶段，确认显示“阶段不存在”；
9. 选择一个没有当前字段的阶段，确认字段变为明确未选择状态；
10. 返回主页后重新进入编辑模式，确认旧名称错误、表达式选择路径和未提交引用本地状态均已清除。

若手工测试失败，同一 Worker 只允许修正一次，并重新执行自动验证及受影响手工项。

**完成标准**：自动化测试通过且用户确认 GUI 手工测试通过。

---

### 步骤 9：阶段 2 应用级回归和资料收尾

**目标**：覆盖草稿协议、完整校验、保存重载和生命周期回归，并清理阶段 2 残留。

**主要文件**：

- `tests/edit_workflow.rs`
- `tests/config_domain.rs`
- `tests/production_workflow.rs`
- `tests/shutdown_workflow.rs`
- 阶段 2 直接影响的其他测试
- `docs/plan/v2/exec/02-stage-editor-expression-log.md`

**实施内容**：

1. 回归名称修改、判定规则修改、校验、测试检查、保存和重新加载。
2. 验证名称修改不改变 StageId、阶段参数引用或 DecisionRule 引用。
3. 验证有效下拉结果保存后仍是原类型化 StageId/DecisionFieldId。
4. 验证失效引用草稿可暂存，但 ValidateDraft、SaveDraft 和 StartTestInspection 继续由完整校验拒绝。
5. 回归版本冲突、ConfigInvalid、响应/快照乱序、返回主页和关机。
6. 检索并删除正常 StageOutputRef 编辑流程中的自由文本输入和展示文本反解析。
7. 检索确认 GUI 没有 OperatorRegistry、Builder 或 ExecutableOperator 所有权。
8. 不实现阶段 3 及后续能力。

**测试拆分要求**：

不得把全部场景堆入单个超长测试。至少按以下组拆分：

- 名称 mutation 与版本协调；
- 候选、顺序和重复名称；
- 类型过滤；
- 失效引用及完整校验拒绝；
- 保存重载与生命周期清理。

**验证**：

```bash
cargo test --test edit_workflow
cargo test --test config_domain
cargo test --test production_workflow
cargo test --test shutdown_workflow
cargo test --all-targets --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成标准**：阶段 2 的目录、名称编辑、引用选择、完整校验和生命周期回归全部通过，执行日志完整。

## 7. 最终项目级验收

全部步骤完成并分别提交后，监督者执行：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
git diff --check
git status --short
```

随后复核从阶段 2 起点到当前 HEAD 的完整 diff：

- `OperatorEditorCatalog` 只含编辑元数据，不含执行能力；
- GUI 只持有目录，不持有 OperatorRegistry；
- 目录和候选顺序稳定；
- 阶段名称提交只产生一个 SetStageDisplayName；
- 名称失败恢复权威值并定位具体字段；
- StageOutputRef 正常编辑流程没有自由文本 ID 输入；
- 选择结果不解析展示文本；
- DecisionRule 不受阶段前向引用限制；
- 类型过滤不执行隐式转换，也不替代完整校验；
- 失效引用保留原值且不自动修复；
- 表达式提交只产生一个 SetDecisionRule；
- ValidateDraft、SaveDraft 和测试检查仍拒绝失效引用；
- 返回主页、模式变化和关机清除本地编辑状态；
- GUI 手工测试结果已记录；
- 没有实现通用参数表单或阶段 3～6 功能；
- 执行前已有用户改动未被误提交。

所有门禁通过后，创建阶段 2 汇总提交；若分步提交已完整覆盖交付物，汇总提交只更新执行日志和阶段状态，不重复改写实现。

## 8. 交付物

- 更新后的阶段 2 正式规约；
- 含稳定用户显示名的 OperatorDescriptor；
- 不含执行能力的 OperatorEditorCatalog；
- 应用启动后的 GUI 只读目录依赖；
- ReferenceCandidate、空候选原因和失效引用状态纯逻辑；
- 上下文类型过滤纯逻辑；
- 阶段显示名称 GUI 编辑闭环；
- 类型化 StageOutputRef 下拉编辑器；
- 目录、候选、过滤、草稿协议和生命周期自动化测试；
- 用户确认的 GUI 手工测试记录；
- `02-stage-editor-expression-log.md` 执行日志。
