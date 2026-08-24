# 阶段 1 执行计划：规约、配置与阶段模型基础

## 1. 目的

本文件指导子智能体实施 [阶段 1：规约、配置与阶段模型基础](../01-contract-config-foundation.md)。实施完成后，应用只接受和保存 `format_version = 2`，每个 `StageConfig` 都具有合法的 `display_name`，并在领域模型、草稿修改、Inspection Plan、快照和只读 GUI 展示中保持该值。

本计划只覆盖阶段 1，不实现阶段名称编辑控件、表达式引用下拉菜单、颜色提取、颜色算子语义变更或轮廓算子。

## 2. 已批准的稳定决策

### 2.1 `display_name` 约束

`display_name` 使用 `String` 表示，约束如下：

- 长度为 1～128 个 Unicode 标量值；
- 不得包含 Unicode 控制字符；
- 允许首尾空白；
- 不执行裁剪、大小写折叠或 Unicode 规范化；
- 同一方案内允许重复；
- 稳定错误码为：
  - `stage.display_name.empty`；
  - `stage.display_name.too_long`；
  - `stage.display_name.invalid_character`；
- 结构化位置使用 `StageLocation::DisplayName`。

字段校验顺序必须先定位目标阶段，再校验新名称。完整配置校验按阶段数组顺序检查 `display_name`。

### 2.2 生产阶段预览

移除生产快照对 `color_mean_match` 的硬断言，使用封闭预览类型：

```text
ProductionStagePreview
├── stage_id
├── display_name
├── enabled
└── visualization: ProductionStageVisualization

ProductionStageVisualization
├── ColorRoi(NormalizedRoi)
└── None
```

阶段 1 中，`color_mean_match` 映射为 `ColorRoi`；其他已注册算子映射为 `None`。快照不得暴露任意 `ParameterValue`、可执行算子、OperatorDescriptor 或 Inspection Plan。

### 2.3 身份与展示

- `stage_id` 继续用于引用、执行、结果关联和内部选择；
- `display_name` 只用于展示，不参与身份、唯一性和执行裁决；
- Inspection Plan 中每个可执行阶段保留构建时的 `display_name`；
- GUI 优先展示 `display_name`，并同时显示 `stage_id` 以处理重复名称；
- 本阶段只读展示名称，不增加编辑控件。

## 3. 通用执行规则

每个步骤由一个新的 Worker 执行。Worker 只能读取本计划、当前步骤指定的文件和完成该步骤所必需的直接依赖，不得执行后续步骤或创建子智能体。

每个 Worker 必须：

1. 修改本步骤列出的文件；
2. 补充或更新本步骤要求的测试；
3. 运行本步骤规定的验证命令；
4. 报告修改文件、验证结果、偏差和阻塞；
5. 遇到未批准的接口选择、范围扩张或规约冲突时停止并联系监督者；
6. 不提交代码，由监督者复核后提交；
7. 不修改或提交执行开始前已经存在的无关工作区改动。

监督者在每步完成后进行轻量复核。无偏差时单独提交该步骤；出现偏差时只允许同一 Worker 修正一次，第二次仍失败则停止执行并联系用户。

执行日志不得写入本文件。实施时另建 `docs/plan/v2/exec/01-contract-config-foundation-log.md`，只记录步骤状态、提交号、验证结果和遗留问题。

## 4. 基线确认

正式执行步骤 1 前，由监督者完成：

```bash
git status --short
cargo test --all-targets --all-features
```

要求：

- 记录现有未提交文件，后续提交不得误纳入；
- 基线测试失败时停止，不得把既有失败混入阶段 1 修改；
- 不要求为基线确认创建提交。

## 5. 分步实施

### 步骤 1：固定 v2 配置和阶段领域规约

**目标**：先使配置格式、阶段名称和 Plan 展示身份成为正式规约。

**主要文件**：

- `docs/core/Contract/ConfigFileFormat.md`
- `docs/core/Contract/SchemeAndOperators.md`
- `docs/core/Architecture.md`
- `docs/README.md`

**实施内容**：

1. 将配置文件格式规约改为当前实现只支持 v2；不得保留声称当前读取器接受 v1 的表述。
2. 定义 `ConfigFileV2`、`StageConfigV2` 和完整 JSON 示例。
3. 固定 `format_version` 只能是 JSON 整数 `2`；v1、未知版本、缺失版本及非整数版本均在 Decode 阶段失败。
4. 固定 Stage 字段顺序为 `stage_id`、`display_name`、`operator_id`、`enabled`、`parameters`。
5. 写入第 2.1 节的名称约束、错误码、`StageLocation::DisplayName` 和首错顺序。
6. 在 `DraftMutation` 中加入 `SetStageDisplayName { stage_id, display_name }`，明确原子提交和引用不变规则。
7. 明确 Inspection Plan 的可执行阶段保留 `display_name`，但执行和引用只按 `stage_id` 裁决。
8. 在架构文档中更新 StageConfig、Plan 展示身份和生产阶段预览边界。
9. 更新文档索引，使配置格式规约描述指向 v2；不得修改历史 v1、v1.5 范围事实。

**禁止事项**：

- 不描述 v1 迁移、兼容读取或降级保存；
- 不提前定义阶段 2 的 GUI 名称编辑交互；
- 不改变 Scheme 名称现有规则。

**验证**：

```bash
git diff --check
```

并人工检索确认正式规约中不存在把当前格式称为“只接受 `format_version = 1`”的残留表述。

**完成标准**：规约能够独立回答 v2 结构、名称约束、错误位置、错误码、修改语义和 Plan 保留规则。

---

### 步骤 2：同步消息、用例、资源和系统不变量

**目标**：补齐跨组件草稿、快照和资源契约，避免只修改局部配置规约。

**主要文件**：

- `docs/core/Contract/Messages.md`
- `docs/core/Contract/UseCases.md`
- `docs/core/Contract/Resources.md`
- `docs/core/Contract/SystemInvariants.md`

**实施内容**：

1. 将完整 Draft Config、DraftConfigSnapshot 和 StageConfig 更新为包含 `display_name`。
2. 在修改草稿用例中加入 `SetStageDisplayName` 的先定位、再校验、单次提交和失败不变规则。
3. 明确成功响应与草稿快照仍遵守既有 `draft_version` 乱序观察协议。
4. 明确旧快照可延长名称值的物理存活期，但不延长旧草稿逻辑有效期。
5. 明确 Plan 固定 `display_name`，后续草稿修改或文件变化不改变已接受任务的展示身份。
6. 增补或更新系统级不变量：名称修改不得改变 StageId、引用、阶段顺序、算子、参数或启用状态；失败不得发布部分快照。
7. 保留既有 App Controller 单一提交者和 GUI 只持有不可变快照的边界。

**验证**：

```bash
git diff --check
```

人工交叉检查 `Messages.md`、`UseCases.md`、`Resources.md` 中的完整草稿结构一致。

**完成标准**：跨组件规约不存在遗漏 `display_name` 的完整 StageConfig 或草稿定义。

---

### 步骤 3：增加名称校验和结构化错误基础

**目标**：先加入可独立测试的名称校验能力和错误位置，不改变磁盘格式。

**主要文件**：

- `src/scheme/error.rs`
- `src/scheme/validation.rs`
- `src/scheme/mutation.rs`
- 对应单元测试文件

**实施内容**：

1. 增加 `StageLocation::DisplayName`。
2. 提取或新增共享的 `display_name` 校验函数，避免完整校验与 mutation 使用两套规则。
3. 精确实现 1～128 Unicode 标量值、禁止控制字符、允许首尾空白的规则。
4. 返回第 2.1 节固定的错误码和调用方提供的阶段位置。
5. 不在本步骤加入 `StageConfig.display_name` 或 `DraftMutation::SetStageDisplayName`。

**测试要求**：

- 空字符串；
- 1 和 128 个 Unicode 标量值；
- 129 个 Unicode 标量值；
- ASCII、中文和多字节字符计数；
- 控制字符；
- 首尾空白合法；
- diagnostic 不作为断言分支依据。

**验证**：

```bash
cargo test scheme::
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：名称规则具有单一实现入口，结构化位置和稳定错误码可独立测试。

---

### 步骤 4：迁移 StageConfig、严格 v2 codec 和 fixtures

**目标**：完成不可拆分的模型与磁盘格式切换，并使项目恢复全量可编译状态。

**主要文件**：

- `src/scheme/model.rs`
- `src/scheme/codec.rs`
- `src/scheme/validation.rs`
- 所有直接构造 `StageConfig` 的源码和测试辅助代码
- `src/scheme/codec_tests.rs`
- `tests/config_codec.rs`
- `tests/config_domain.rs`
- `tests/fixtures/config/*.json`
- 使用内联配置 JSON 的应用与集成测试

**实施内容**：

1. 为 `StageConfig` 增加必填 `display_name: String`。
2. 完整配置校验在阶段标识和算子检查前按批准顺序校验每个名称，并使用 `StageLocation::DisplayName`。
3. codec 只接受 JSON 整数 `2`，诊断明确当前只支持版本 2。
4. `StageWire.display_name` 必填，继续拒绝重复和未知字段，不提供 serde 默认值。
5. 编码器固定写出 `format_version = 2` 和批准的 Stage 字段顺序。
6. 更新所有正常运行、GUI、单元和集成测试构造器，为每个 Stage 显式提供合法名称。
7. 新建 v2 规范与 canonical fixtures；更新运行期、GUI、文档示例使用的 fixture 文件名和内容。
8. 只保留一个最小 v1 fixture，用于断言版本不匹配；删除或改名其他不再表达有效输入的 v1 fixture。
9. 不在测试辅助代码中自动补充缺失名称。

**测试要求**：

- v2 规范文件解码、校验、编码后字节稳定；
- Stage 字段输出顺序稳定；
- v1、未知版本、缺失版本、浮点版本和字符串版本均在 Decode 阶段失败；
- `display_name` 缺失、重复、类型错误和未知外围字段均在 Decode 阶段失败；
- 非法名称能够解码，但完整校验返回对应 `ConfigInvalid`；
- 保存后重新加载保持名称和阶段顺序；
- 空阶段方案可读写；
- Float64 与 Int64 现有词法规则不回归。

**验证**：

```bash
cargo test --test config_codec
cargo test --test config_domain
cargo test scheme::codec
cargo test scheme::validation
cargo test --all-targets --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：代码和全部测试资料不再把 v1 当作有效当前配置；缺失 `display_name` 不会被隐式补全。

---

### 步骤 5：实现 `SetStageDisplayName` 草稿修改闭环

**目标**：实现纯候选修改、App Controller 原子提交和版本协议。

**主要文件**：

- `src/scheme/model.rs`
- `src/scheme/mutation.rs`
- `src/scheme/mutation_tests.rs`
- `src/app_controller/actor_tests/commands.rs` 或现有草稿修改测试文件
- `tests/edit_workflow.rs`

**实施内容**：

1. 增加 `DraftMutation::SetStageDisplayName { stage_id, display_name }`。
2. mutation 先查找阶段；不存在时返回既有 `stage.not_found` 和最近的结构化父位置。
3. 找到阶段后使用步骤 3 的共享校验函数和 `StageLocation::DisplayName`。
4. 成功时只替换指定阶段的名称；不得改变 StageId、OperatorId、启用状态、参数、阶段顺序、DecisionRule 或任何引用。
5. `ReplaceStageDefinition`、`ReplaceStageParameters`、移动和启停继续保留原名称。
6. App Controller 沿用现有单 mutation 提交路径；成功只递增一次 `draft_version`，失败不改变草稿、版本或快照。

**测试要求**：

- 成功只修改目标名称；
- 重复名称成功；
- 目标不存在时先返回 `stage.not_found`，即使新名称本身无效；
- 三个名称错误码和 `StageLocation::DisplayName`；
- StageId、表达式引用和阶段参数引用保持不变；
- 成功响应与快照两种观察顺序；
- 版本冲突不执行名称校验或修改；
- 其他阶段 mutation 不隐式改变名称。

**验证**：

```bash
cargo test scheme::mutation
cargo test app_controller::actor_tests::commands
cargo test --test edit_workflow
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：名称修改完整经过 App Controller 的既有可靠响应与草稿版本协议。

---

### 步骤 6：在 Inspection Plan 中固定显示名称

**目标**：使检查执行使用的不可变 Plan 保留构建时展示身份。

**主要文件**：

- `src/scheme/plan.rs`
- `src/scheme/plan_tests.rs`
- 必要的 Inspection Core 或展示测试辅助构造器

**实施内容**：

1. 为 `ExecutableStage` 增加私有 `display_name` 和只读访问器。
2. 正式 Plan 构建从启用 StageConfig 克隆名称；禁用阶段仍不进入可执行阶段。
3. Debug 输出包含可检查的名称，不暴露可执行内部对象。
4. 测试用 synthetic 构造器显式接收名称，禁止用 StageId 隐式补名称。
5. 不改变阶段输出关联、表达式绑定、Core 执行或错误裁决；这些仍只使用 StageId。

**测试要求**：

- 构建后名称与配置一致；
- 重复名称不影响构建；
- 修改或丢弃源配置不改变既有 Plan 名称；
- 禁用阶段不进入 Plan；
- 阶段顺序和 StageId 绑定保持不变。

**验证**：

```bash
cargo test scheme::plan
cargo test inspection::core
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**完成标准**：Plan 展示身份已固定，执行身份和引用语义没有变化。

---

### 步骤 7：泛化生产快照并只读展示名称

**目标**：移除单算子硬断言，在编辑和生产 GUI 中只读显示名称。

**主要文件**：

- `src/app_controller/snapshot.rs`
- `src/gui/edit.rs`
- `src/gui/edit_views.rs`
- `src/gui/views.rs`
- `src/gui/roi.rs`
- `src/gui/stage_selection.rs`
- `src/gui_tests.rs` 及相关模块内测试

**实施内容**：

1. 按第 2.2 节增加 `ProductionStageVisualization` 和 `display_name`。
2. 生产快照只将已启用 `color_mean_match` 参数解析为 `ColorRoi`；其他已注册算子使用 `None`，不得 panic。
3. DraftConfigSnapshot 继续通过完整 StageConfig 自动携带名称。
4. 编辑表单只保存名称的只读副本，不增加输入框、提交按钮或新 GUI 消息。
5. 编辑和生产阶段列表优先显示 `display_name`，同时显示 `stage_id`；重复名称仍可按 StageId 正确选择。
6. ROI 选择和内部选择状态继续使用 StageId；名称不得成为查找键。
7. ROI 不适用时使用明确缺省表示，不读取任意参数猜测 ROI。
8. 快照构造保持纯函数，不读取文件、Latest Frame Store 或 Inspection Plan。

**自动化测试要求**：

- 编辑快照完整保留名称且独立于 AppState 存活；
- 生产快照保留名称、阶段顺序和所有权；
- `color_mean_match` 得到 `ColorRoi`；非颜色算子得到 `None` 且不 panic；
- 重复名称可按不同 StageId 选择；
- GUI 刷新旧快照时不把名称作为身份；
- 阶段列表标签包含名称和 StageId；
- 本阶段不存在名称编辑消息或控件。

**自动验证**：

```bash
cargo test app_controller::snapshot
cargo test gui
cargo test --all-targets --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

**GUI 手工测试门禁**：

自动验证通过后，Worker 停止并向监督者提交手工测试清单。监督者必须联系用户执行以下测试，在用户反馈结果前不得将本步骤标记完成：

1. 使用包含两个不同名称阶段的 v2 配置进入编辑模式，阶段列表显示 `display_name` 和 `stage_id`；
2. 使用两个重复 `display_name`、不同 `stage_id` 的阶段，分别选择时参数和 ROI 对应正确阶段；
3. 确认编辑界面没有名称编辑控件；
4. 进入生产模式，阶段列表显示名称和 StageId，颜色阶段 ROI 正常显示；
5. 使用含非颜色已注册算子的有效测试配置时，生产界面不崩溃且无 ROI；
6. 尝试打开 v1 配置时得到配置加载失败，应用不崩溃且保持原模式。

若手工测试失败，同一 Worker只允许修正一次并重新执行自动验证与受影响手工项。

**完成标准**：自动化测试通过且用户确认 GUI 手工测试通过。

---

### 步骤 8：阶段 1 回归与资料清理

**目标**：覆盖阶段 1 的应用级回归，清理残留 v1 当前格式假设。

**主要文件**：

- `tests/edit_workflow.rs`
- `tests/production_workflow.rs`
- 其他直接受影响的集成测试
- 示例配置和测试 fixture
- 阶段 1 实施中遗漏的注释或模块文档

**实施内容**：

1. 回归进入编辑、进入生产、校验、测试检查、保存和重新加载流程。
2. 回归禁用、移动、删除、替换阶段以及空执行方案。
3. 回归取消、返回主页和关机流程。
4. 断言保存后的 v2 文件保留每个名称、阶段顺序和新 revision。
5. 检索并处理源码、测试和有效 fixture 中的当前 v1 格式假设；历史文档事实和唯一的 v1 拒绝 fixture 除外。
6. 不扩展到阶段 2 或后续功能。

**验证**：

```bash
cargo test --test edit_workflow
cargo test --test production_workflow
cargo test --test shutdown_workflow
cargo test --all-targets --all-features
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

**完成标准**：阶段 1 的领域、codec、应用流程和既有生命周期回归全部通过。

## 6. 最终项目级验收

全部步骤完成并分别提交后，监督者执行：

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
git diff --check
git status --short
```

随后复核从阶段 1 起点到当前 HEAD 的完整 diff：

- 只接受和保存 `format_version = 2`；
- 每个 StageConfig 都有合法 `display_name`；
- 名称错误具有稳定 code 和结构化 location；
- 名称 mutation 不改变 StageId 或引用；
- Plan、草稿快照和生产快照保留名称；
- 生产快照不存在颜色算子硬断言；
- GUI 没有提前加入名称编辑控件；
- v1 只作为拒绝输入存在；
- 没有实现阶段 2～6 的功能；
- GUI 手工测试结果已记录在执行日志中；
- 工作区中执行前已有的用户改动未被误提交。

所有门禁通过后，创建阶段 1 汇总提交；若各步骤提交已经完整覆盖交付物，汇总提交只更新执行日志和阶段状态，不重复改写实现。

## 7. 交付物

- 更新后的 v2 正式规约；
- 含 `display_name` 的 StageConfig、完整校验和结构化错误；
- `SetStageDisplayName` 草稿修改闭环；
- 严格 v2 codec、规范 fixture 和拒绝 v1 测试；
- 保留名称的不可变 Inspection Plan；
- 泛化后的生产阶段快照；
- 编辑与生产 GUI 的只读名称展示；
- 自动化验证结果和用户 GUI 手工测试记录。
